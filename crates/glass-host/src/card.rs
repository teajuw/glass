//! The live card in a Claude chat: this computer's screen and what the agent is doing, in
//! one stream, and the few things the person can do from there. Owner-only, at
//! `/agent/v1/live`; `glass live` pipes it to the card's own server, so the token stays here.
//!
//! GET streams parts: a 4-byte length (big-endian, of what follows it), a kind byte, then
//! - kind 1: JSON. `hello`, `status`, `asks`, `did` (something the agent just did), and
//!   `tick` (whether the screen is locked, and until when it's kept on)
//! - kind 2: video. A flags byte (1: keyframe, 2: HEVC), then the picture as the encoder
//!   made it (Annex B). A reader that falls behind skips to the next keyframe.
//!
//! POST takes one [`Order`]. There's deliberately no "yes" and no "carry on after a stop":
//! an agent using this computer's screen could press those itself. They stay in Glass.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Response, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use glass_proto::InputEvent;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::computer;
use crate::control::ServerMsg;
use crate::media::EncodedFrame;

const PATH: &str = "/agent/v1/live";
const JSON: u8 = 1;
const VIDEO: u8 = 2;
const KEYFRAME: u8 = 1;
const HEVC: u8 = 2;
/// Parts waiting for a slow reader before video is skipped.
const WAITING: usize = 32;
/// Sent this often even when nothing changes, so a reader can tell a still screen from a dead link.
const TICK: Duration = Duration::from_secs(2);
/// Between requests for a keyframe to start again on.
const ASK_AGAIN: Duration = Duration::from_millis(300);
const LONGEST_TEXT: usize = 500;

pub fn routes() -> axum::Router {
    axum::Router::new().route(PATH, get(watch).post(order))
}

type Peer = ConnectInfo<SocketAddr>;

async fn refuse(peer: &Peer, headers: &HeaderMap) -> Option<Response<Body>> {
    (!crate::forward::is_owner(peer.0.ip(), headers).await)
        .then(|| (StatusCode::FORBIDDEN, Json(json!({ "error": "owner only" }))).into_response())
}

fn part(kind: u8, head: &[u8], body: &[u8]) -> Bytes {
    let len = 1 + head.len() + body.len();
    let mut out = Vec::with_capacity(4 + len);
    out.extend_from_slice(&(len as u32).to_be_bytes());
    out.push(kind);
    out.extend_from_slice(head);
    out.extend_from_slice(body);
    out.into()
}

fn say(v: Value) -> Bytes {
    part(JSON, &[], v.to_string().as_bytes())
}

fn picture(f: &EncodedFrame) -> Bytes {
    let flags = if f.keyframe { KEYFRAME } else { 0 } | if f.hevc { HEVC } else { 0 };
    part(VIDEO, &[flags], &f.data)
}

/// Questions the card shows. Letting a new agent in is Glass's own business.
fn asks() -> Vec<Value> {
    computer::asks().into_iter().filter(|a| a["kind"] != "consent").collect()
}

/// Whether the screen is locked, and until when it's kept on for a job.
async fn screen() -> Value {
    let locked = tokio::task::spawn_blocking(crate::unlock::locked).await.unwrap_or(false);
    json!({ "t": "tick", "locked": locked, "awake": crate::awake::until() })
}

fn status() -> Value {
    json!({ "t": "status", "status": computer::status() })
}

/// What the card hears about an event, if anything.
fn heard(msg: ServerMsg) -> Option<Value> {
    Some(match msg {
        ServerMsg::AgentStatus { .. } => status(),
        ServerMsg::AgentAsk { .. } | ServerMsg::AgentAnswered { .. } => json!({ "t": "asks", "asks": asks() }),
        ServerMsg::AgentAction { agent, kind, detail, .. } => json!({ "t": "did", "agent": agent, "kind": kind, "detail": detail }),
        _ => return None,
    })
}

/// Which pictures a reader gets: nothing that would decode as garbage after one was missed.
#[derive(Default)]
struct Gate {
    started: bool,
}

impl Gate {
    /// Whether to send this frame.
    fn pass(&mut self, keyframe: bool) -> bool {
        self.started |= keyframe;
        self.started
    }

    fn missed(&mut self) {
        self.started = false;
    }
}

async fn watch(peer: Peer, headers: HeaderMap) -> Response<Body> {
    if let Some(r) = refuse(&peer, &headers).await {
        return r;
    }
    let Some(shared) = crate::server::shared() else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "Glass isn't ready" }))).into_response();
    };
    let (tx, rx) = mpsc::channel::<Bytes>(WAITING);
    tokio::spawn(async move {
        // Subscribed before the first picture and the first state, so nothing falls between.
        let mut frames = shared.frames.subscribe();
        let mut events = shared.events.subscribe();
        let _pointer = crate::cursor::bake();
        let _capture = crate::media::hold_capture(shared.video.clone());
        // The card's decoder is a browser's: H.264 is the one they all have.
        let mut id = [0u8; 8];
        let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id);
        let _codec = crate::codec::joined(u64::from_le_bytes(id), false, false);
        let hello = json!({ "t": "hello", "status": computer::status(), "asks": asks() });
        if tx.send(say(hello)).await.is_err() {
            return;
        }
        shared.video.request_keyframe(Some(0));
        let mut gate = Gate::default();
        let mut tick = tokio::time::interval(TICK);
        let mut asked = Instant::now();
        loop {
            let out = tokio::select! {
                _ = tx.closed() => return,
                _ = tick.tick() => {
                    if !gate.started {
                        // A still screen sends nothing by itself.
                        shared.video.request_keyframe(Some(0));
                    }
                    say(screen().await)
                }
                e = events.recv() => match e {
                    Ok(msg) => match heard(msg) {
                        Some(v) => say(v),
                        None => continue,
                    },
                    Err(broadcast::error::RecvError::Lagged(_)) => say(json!({ "t": "hello", "status": computer::status(), "asks": asks() })),
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                f = frames.recv() => {
                    match f {
                        Ok(f) if f.stream != 0 => {}
                        Ok(f) if !gate.pass(f.keyframe) => {
                            // The reader has caught up: start again.
                            if tx.capacity() > WAITING / 2 && asked.elapsed() > ASK_AGAIN {
                                asked = Instant::now();
                                shared.video.request_keyframe(Some(0));
                            }
                        }
                        // Room is kept for state: a Stop has to show even on a slow link.
                        Ok(f) if tx.capacity() > WAITING / 4 => { let _ = tx.try_send(picture(&f)); }
                        Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {
                            gate.missed();
                        }
                        Err(broadcast::error::RecvError::Closed) => return,
                    }
                    continue;
                }
            };
            if tx.send(out).await.is_err() {
                return;
            }
        }
    });
    let body = Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|b| (Ok::<_, std::convert::Infallible>(b), rx))
    }));
    ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response()
}

/// What the person can do from the card. `x`, `y` are 0..1 of the picture.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Order {
    Stop,
    /// No to a question.
    No { id: u64 },
    /// How things stand: stopped or paused, locked, kept awake.
    State,
    /// An agent asks to keep the screen on for a job. The owner says yes in Glass.
    Awake { minutes: u32, #[serde(default)] why: String },
    /// The person has the computer: agents wait a few seconds after the last of these.
    Hold,
    Click { x: f32, y: f32, #[serde(default)] right: bool, #[serde(default)] double: bool },
    Scroll { x: f32, y: f32, dx: f32, dy: f32 },
    Text { text: String },
    Keys { keys: String },
}

fn point(x: f32, y: f32) -> InputEvent {
    InputEvent::MouseMove { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0), stream: 0 }
}

/// The input an order is, for the ones that are.
fn input(order: &Order) -> Result<Vec<InputEvent>, String> {
    Ok(match order {
        Order::Click { x, y, right, double } => {
            let button = if *right { 2 } else { 0 };
            let mut out = vec![point(*x, *y)];
            for _ in 0..if *double { 2 } else { 1 } {
                out.extend([InputEvent::MouseDown { button }, InputEvent::MouseUp { button }]);
            }
            out
        }
        Order::Scroll { x, y, dx, dy } => vec![point(*x, *y), InputEvent::Scroll { dx: *dx, dy: *dy }],
        Order::Keys { keys } => {
            let codes = crate::keys::combo(keys)?;
            let down = codes.iter().map(|&keycode| InputEvent::KeyDown { keycode });
            down.chain(codes.iter().rev().map(|&keycode| InputEvent::KeyUp { keycode })).collect()
        }
        _ => Vec::new(),
    })
}

fn carry_out(order: Order) -> Result<Value, String> {
    let done = json!({ "ok": true });
    match &order {
        Order::Stop => {
            computer::control("stop");
            return Ok(done);
        }
        Order::No { id } => {
            if !asks().iter().any(|a| a["id"].as_u64() == Some(*id)) {
                return Err("That question was already answered.".into());
            }
            computer::answer_from(*id, computer::Answer { ok: false, note: None }, true);
            return Ok(done);
        }
        Order::State => {
            return Ok(json!({ "status": computer::status(), "locked": crate::unlock::locked(), "awake": crate::awake::until() }));
        }
        Order::Awake { minutes, why } => return crate::awake::request(*minutes, why),
        _ => {}
    }
    let shared = crate::server::shared().ok_or("Glass isn't ready")?;
    computer::human_input();
    if let Order::Text { text } = &order {
        if text.chars().count() > LONGEST_TEXT {
            return Err("That's too much text at once.".into());
        }
        if !shared.injector.lock().unwrap().type_text(text) {
            let mut events = Vec::new();
            for c in text.chars() {
                events.extend(crate::keys::char_events(c).ok_or_else(|| format!("can't type {c:?} on this computer"))?);
            }
            let mut sink = shared.injector.lock().unwrap();
            events.into_iter().for_each(|e| sink.handle(e));
        }
        return Ok(done);
    }
    let events = input(&order)?;
    let mut sink = shared.injector.lock().unwrap();
    events.into_iter().for_each(|e| sink.handle(e));
    Ok(done)
}

async fn order(peer: Peer, headers: HeaderMap, body: Bytes) -> Response<Body> {
    if let Some(r) = refuse(&peer, &headers).await {
        return r;
    }
    let order = match serde_json::from_slice::<Order>(&body) {
        Ok(o) => o,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    match tokio::task::spawn_blocking(move || carry_out(order)).await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => (StatusCode::CONFLICT, Json(json!({ "error": e }))).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

/// `glass live`: the stream on stdout, orders as JSON lines on stdin. Orders are answered in
/// the stream, only when refused (`{"t":"refused","why":…}`). Ends when either side does.
/// With `order`, just that one order and its answer.
pub fn run(machine: Option<String>, url: Option<String>, token_file: Option<PathBuf>, order: Option<&str>) -> Result<()> {
    use std::io::{BufRead, Read, Write};
    let (name, base, token, agent) = crate::mcp::reach(url, machine, token_file)?;
    let address = format!("{base}{PATH}");
    let auth = token.map(|t| format!("Bearer {t}")).unwrap_or_default();
    if let Some(order) = order {
        let order: Value = serde_json::from_str(order)?;
        let resp = agent.post(&address).header("Authorization", &auth).send_json(&order).map_err(|e| anyhow!("can't reach Glass on {name}: {e}"))?;
        let ok = resp.status().is_success();
        // Before `state` and `awake`, a Glass with this route turned them away as unknown.
        if matches!(resp.status().as_u16(), 400 | 404 | 405) {
            bail!("Glass on {name} is too old for that; update it there");
        }
        let v: Value = resp.into_body().read_json().unwrap_or_default();
        if !ok {
            bail!("{}", v["error"].as_str().unwrap_or("Glass refused."));
        }
        println!("{v}");
        return Ok(());
    }
    let resp = agent.get(&address).header("Authorization", &auth).call().map_err(|e| anyhow!("can't reach Glass on {name}: {e}"))?;
    match resp.status().as_u16() {
        200 => {}
        403 => bail!("{name} only lets its owner's devices watch it"),
        404 | 405 => bail!("Glass on {name} is too old for live video; update it there"),
        s => bail!("Glass on {name} answered {s}"),
    }
    // Whole parts only: a refusal is written between them, never inside one.
    let out = std::sync::Arc::new(std::sync::Mutex::new(std::io::stdout()));
    let refusals = out.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(order) = serde_json::from_str::<Value>(&line) else { continue };
            let why = match agent.post(&address).header("Authorization", &auth).send_json(&order) {
                Ok(r) if r.status().is_success() => continue,
                Ok(r) => r.into_body().read_json::<Value>().ok().and_then(|v| v["error"].as_str().map(String::from)).unwrap_or_else(|| "Glass refused.".into()),
                Err(e) => format!("can't reach Glass: {e}"),
            };
            let mut out = refusals.lock().unwrap();
            let _ = out.write_all(&say(json!({ "t": "refused", "do": order["do"], "why": why }))).and_then(|()| out.flush());
        }
        std::process::exit(0);
    });
    let mut from = resp.into_body().into_reader();
    let mut len = [0u8; 4];
    let mut body = Vec::new();
    loop {
        from.read_exact(&mut len).map_err(|_| anyhow!("Glass on {name} went away"))?;
        body.resize(u32::from_be_bytes(len) as usize, 0);
        from.read_exact(&mut body).map_err(|_| anyhow!("Glass on {name} went away"))?;
        let mut out = out.lock().unwrap();
        out.write_all(&len)?;
        out.write_all(&body)?;
        out.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_say_their_length_and_kind() {
        let f = EncodedFrame { stream: 0, data: vec![9, 9, 9], keyframe: true, capture_us: 0, hevc: false, refresh: false };
        assert_eq!(&picture(&f)[..], &[0, 0, 0, 5, VIDEO, KEYFRAME, 9, 9, 9]);
        assert_eq!(&say(json!(1))[..], &[0, 0, 0, 2, JSON, b'1']);
    }

    #[test]
    fn video_starts_and_restarts_on_a_keyframe() {
        let mut g = Gate::default();
        assert!(!g.pass(false));
        assert!(g.pass(true) && g.pass(false));
        g.missed();
        assert!(!g.pass(false) && g.pass(true));
    }

    #[test]
    fn the_card_cannot_say_yes_or_undo_a_stop() {
        for o in [json!({ "do": "yes", "id": 1 }), json!({ "do": "allow" }), json!({ "do": "resume" }), json!({ "do": "awake_yes" }), json!({ "do": "no", "id": 1, "ok": true })] {
            match serde_json::from_value::<Order>(o) {
                Err(_) | Ok(Order::No { .. }) => {}
                Ok(o) => panic!("{o:?}"),
            }
        }
    }

    #[test]
    fn orders_become_input() {
        let click: Order = serde_json::from_value(json!({ "do": "click", "x": 2.0, "y": 0.5, "right": true })).unwrap();
        assert_eq!(input(&click).unwrap(), vec![
            InputEvent::MouseMove { x: 1.0, y: 0.5, stream: 0 },
            InputEvent::MouseDown { button: 2 },
            InputEvent::MouseUp { button: 2 },
        ]);
        let keys: Order = serde_json::from_value(json!({ "do": "keys", "keys": "cmd+nope" })).unwrap();
        assert!(input(&keys).is_err());
        assert!(input(&Order::Hold).unwrap().is_empty());
    }
}
