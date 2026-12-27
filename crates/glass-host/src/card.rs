//! The live card in a Claude chat: this computer's screen and what the agent is doing, in
//! one stream, and the few things the person can do from there. Owner-only, at
//! `/agent/v1/live`; `glass live` pipes it to the card's own server, so the token stays here.
//!
//! GET streams parts: a 4-byte length (big-endian, of what follows it), a kind byte, then
//! - kind 1: JSON. `hello` (with this stream's number, `feed`), `status`, `asks`, `did` (something the agent just did), and
//!   `tick` (whether the screen is locked, and until when it's kept on). While the person
//!   has the computer from here, `pointer`: its image, for the card to draw under their own
//!   hand at once. It's left out of the video meanwhile, where it would trail behind.
//! - kind 2: video. A flags byte (1: keyframe, 2: HEVC), then the picture as the encoder
//!   made it (Annex B). A reader that falls behind skips to the next keyframe.
//!
//! POST takes one [`Order`], or a list of them in order. There's deliberately no "yes" and no "carry on after a stop":
//! an agent using this computer's screen could press those itself. They stay in Glass.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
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
pub const JSON: u8 = 1;
const VIDEO: u8 = 2;
const KEYFRAME: u8 = 1;
const HEVC: u8 = 2;
/// Parts waiting for a slow reader before video is skipped.
pub const WAITING: usize = 32;
/// Sent this often even when nothing changes, so a reader can tell a still screen from a dead link.
const TICK: Duration = Duration::from_secs(2);
/// Between requests for a keyframe to start again on.
const ASK_AGAIN: Duration = Duration::from_millis(300);
const LONGEST_TEXT: usize = 500;
/// With nothing at all for this long, not even a tick, the line is dead.
const QUIET: Duration = Duration::from_secs(8);
/// How long an order may take to be answered.
const ANSWER: Duration = Duration::from_secs(10);
/// Orders in one request.
const MOST_AT_ONCE: usize = 256;
/// Without another `hold` for this long, the person's hand is off the computer.
const LET_GO: Duration = Duration::from_secs(5);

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

pub fn say(v: Value) -> Bytes {
    part(JSON, &[], v.to_string().as_bytes())
}

fn picture(f: &EncodedFrame) -> Bytes {
    let flags = if f.keyframe { KEYFRAME } else { 0 } | if f.hevc { HEVC } else { 0 };
    part(VIDEO, &[flags], &f.data)
}

/// Questions the card shows. Letting a new agent in is Glass's own business.
pub fn asks() -> Vec<Value> {
    computer::asks().into_iter().filter(|a| a["kind"] != "consent").collect()
}

/// Whether the screen is locked (and the page to unlock it on, if a passkey can), and until when
/// it's kept on for a job.
pub async fn screen() -> Value {
    let (locked, unlock) = tokio::task::spawn_blocking(|| {
        let locked = crate::unlock::locked();
        (locked, if locked { crate::unlock::page() } else { None })
    })
    .await
    .unwrap_or_default();
    json!({ "t": "tick", "locked": locked, "unlock": unlock, "awake": crate::awake::until() })
}

// ---- The person's hand ----

/// The stream whose reader has the computer and draws the pointer itself, and since when.
struct Hand {
    feed: u32,
    at: Instant,
}

static HAND: Mutex<Option<Hand>> = Mutex::new(None);
static HAND_MOVED: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// Buttons pressed from a card and not let go yet.
static PRESSED: Mutex<[bool; 3]> = Mutex::new([false; 3]);

fn has_hand(feed: u32) -> bool {
    HAND.lock().unwrap().as_ref().is_some_and(|h| h.feed == feed && h.at.elapsed() < LET_GO)
}

fn take_hand(feed: u32) {
    let new = !has_hand(feed);
    *HAND.lock().unwrap() = Some(Hand { feed, at: Instant::now() });
    if new {
        HAND_MOVED.notify_waiters();
    }
}

/// Takes the hand off, and lets go of a button that was still down.
fn let_go(feed: u32) {
    let mut hand = HAND.lock().unwrap();
    if hand.as_ref().is_none_or(|h| h.feed != feed) {
        return;
    }
    *hand = None;
    drop(hand);
    HAND_MOVED.notify_waiters();
    let pressed = std::mem::take(&mut *PRESSED.lock().unwrap());
    if pressed.contains(&true) {
        // Letting go is a click too, and one here can't be told from an agent's.
        crate::gate::acted();
    }
    if let Some(shared) = crate::server::shared() {
        let mut sink = shared.injector.lock().unwrap();
        (0..3u8).filter(|&b| pressed[b as usize]).for_each(|button| sink.handle(InputEvent::MouseUp { button }));
    }
}

/// Ends the hand when its stream does, so nothing stays pressed on a lost connection.
struct Holding(u32);

impl Drop for Holding {
    fn drop(&mut self) {
        let_go(self.0);
    }
}

fn pointer(msg: &ServerMsg) -> Option<Value> {
    let ServerMsg::Cursor { w, h, hx, hy, scale, rgba, .. } = msg else { return None };
    Some(json!({ "t": "pointer", "w": w, "h": h, "hx": hx, "hy": hy, "scale": scale, "rgba": rgba }))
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
    tokio::spawn(feed(tx, shared, new_feed()));
    let body = Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|b| (Ok::<_, std::convert::Infallible>(b), rx))
    }));
    ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response()
}

/// A number for one stream, for its reader to say `hold` with.
pub fn new_feed() -> u32 {
    let mut b = [0u8; 4];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b);
    u32::from_le_bytes(b)
}

/// Sends the parts until the reader goes.
pub async fn feed(tx: mpsc::Sender<Bytes>, shared: std::sync::Arc<crate::server::Shared>, feed: u32) {
    // Subscribed before the first picture and the first state, so nothing falls between.
    let mut frames = shared.frames.subscribe();
    let mut events = shared.events.subscribe();
    let mut pointer_here = crate::cursor::Viewer::new(false, Default::default());
    let mut drawing = false;
    let _holding = Holding(feed);
    let _capture = crate::media::hold_capture(shared.video.clone());
    // The card's decoder is a browser's: H.264 is the one they all have.
    let mut id = [0u8; 8];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id);
    let _codec = crate::codec::joined(u64::from_le_bytes(id), false, false);
    // `feed` also says that this Glass takes `move`, `down` and `up`, and lists of orders.
    let hello = || json!({ "t": "hello", "status": computer::status(), "asks": asks(), "feed": feed });
    if tx.send(say(hello())).await.is_err() {
        return;
    }
    shared.video.request_keyframe(Some(0));
    let mut gate = Gate::default();
    let mut tick = tokio::time::interval(TICK);
    let mut asked = Instant::now();
    loop {
        // Asked for before looking, so a change in between isn't missed.
        let moved = HAND_MOVED.notified();
        let hand = has_hand(feed);
        if hand != drawing {
            drawing = hand;
            pointer_here.set(hand);
            if hand && let Some(p) = crate::cursor::current_shape().as_ref().and_then(pointer) && tx.send(say(p)).await.is_err() {
                return;
            }
        }
        let out = tokio::select! {
            _ = tx.closed() => return,
            _ = moved => continue,
            _ = tick.tick() => {
                if !gate.started {
                    // A still screen sends nothing by itself.
                    shared.video.request_keyframe(Some(0));
                }
                say(screen().await)
            }
            e = events.recv() => match e {
                Ok(msg) => match if drawing { pointer(&msg) } else { None }.or_else(|| heard(msg)) {
                    Some(v) => say(v),
                    None => continue,
                },
                Err(broadcast::error::RecvError::Lagged(_)) => say(hello()),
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
}

/// What the person can do from the card. `x`, `y` are 0..1 of the picture.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Order {
    Stop,
    /// No to a question.
    No { id: u64 },
    /// The person did what they were asked to: only for a question that asks for help. It's no yes
    /// to anything, so it does no harm if an agent presses it: it then has to look at the screen.
    Done { id: u64 },
    /// How things stand: stopped or paused, locked, kept awake.
    State,
    /// An agent asks to keep the screen on for a job. The owner says yes in Glass.
    Awake { minutes: u32, #[serde(default)] why: String },
    /// The person has the computer: agents wait a few seconds after the last of these. With
    /// the stream's number, its reader draws the pointer.
    Hold { #[serde(default)] feed: Option<u32> },
    /// The person gave it back.
    LetGo { feed: u32 },
    Move { x: f32, y: f32 },
    /// A button goes down, or up again: a click, a double click or a drag, as it's done.
    Down { x: f32, y: f32, #[serde(default)] right: bool },
    Up { x: f32, y: f32, #[serde(default)] right: bool },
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
        Order::Move { x, y } => vec![point(*x, *y)],
        Order::Down { x, y, right } => vec![point(*x, *y), InputEvent::MouseDown { button: if *right { 2 } else { 0 } }],
        Order::Up { x, y, right } => vec![point(*x, *y), InputEvent::MouseUp { button: if *right { 2 } else { 0 } }],
        Order::Scroll { x, y, dx, dy } => vec![point(*x, *y), InputEvent::Scroll { dx: *dx, dy: *dy }],
        Order::Keys { keys } => {
            let codes = crate::keys::combo(keys)?;
            let down = codes.iter().map(|&keycode| InputEvent::KeyDown { keycode });
            down.chain(codes.iter().rev().map(|&keycode| InputEvent::KeyUp { keycode })).collect()
        }
        _ => Vec::new(),
    })
}

pub fn carry_out(order: Order) -> Result<Value, String> {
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
        Order::Done { id } => {
            match asks().iter().find(|a| a["id"].as_u64() == Some(*id)) {
                None => return Err("That was already answered.".into()),
                Some(a) if a["kind"] != "help" => return Err("Answer that in Glass.".into()),
                _ => {}
            }
            computer::answer_from(*id, computer::Answer { ok: true, note: None }, true);
            return Ok(done);
        }
        Order::State => {
            return Ok(json!({ "status": computer::status(), "locked": crate::unlock::locked(), "awake": crate::awake::until() }));
        }
        Order::Awake { minutes, why } => return crate::awake::request(*minutes, why),
        Order::LetGo { feed } => {
            let_go(*feed);
            return Ok(done);
        }
        Order::Hold { feed: Some(feed) } => take_hand(*feed),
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
    if events.iter().any(|e| matches!(e, InputEvent::MouseMove { .. })) {
        static CARD: OnceLock<u64> = OnceLock::new();
        crate::cursor::moved_by(*CARD.get_or_init(crate::cursor::new_driver));
    }
    for e in &events {
        match e {
            InputEvent::MouseDown { button } => PRESSED.lock().unwrap()[*button as usize] = true,
            InputEvent::MouseUp { button } => PRESSED.lock().unwrap()[*button as usize] = false,
            _ => {}
        }
    }
    let mut sink = shared.injector.lock().unwrap();
    events.into_iter().for_each(|e| sink.handle(e));
    Ok(done)
}

async fn order(peer: Peer, headers: HeaderMap, body: Bytes) -> Response<Body> {
    if let Some(r) = refuse(&peer, &headers).await {
        return r;
    }
    if body.first() == Some(&b'[') {
        let orders = match serde_json::from_slice::<Vec<Value>>(&body) {
            Ok(o) if o.len() <= MOST_AT_ONCE => o,
            _ => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "not a list of orders" }))).into_response(),
        };
        let carried = tokio::task::spawn_blocking(move || {
            let one = |o: &Value| serde_json::from_value(o.clone()).map_err(|e| e.to_string()).and_then(carry_out);
            orders.iter().filter_map(|o| one(o).err().map(|why| json!({ "do": o["do"], "why": why }))).collect::<Vec<_>>()
        });
        return match carried.await {
            Ok(refused) => Json(json!({ "refused": refused })).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
        };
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

/// Notes when something last came in, however little: a big picture on a slow line is no silence.
struct Heard<R> {
    from: R,
    at: Arc<Mutex<Instant>>,
}

impl<R: std::io::Read> std::io::Read for Heard<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.from.read(buf)?;
        *self.at.lock().unwrap() = Instant::now();
        Ok(n)
    }
}

/// Moves that a later one overtakes are left out: only where the hand is now matters.
fn latest(orders: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(orders.len());
    for o in orders {
        match out.last_mut() {
            Some(last) if last["do"] == "move" && o["do"] == "move" => *last = o,
            _ => out.push(o),
        }
    }
    out
}

/// Where `glass live` sends orders, and where it says which were refused.
struct Post {
    agent: ureq::Agent,
    address: String,
    auth: String,
    out: Arc<Mutex<std::io::Stdout>>,
    /// The other Glass takes a list of them.
    lists: AtomicBool,
}

impl Post {
    fn send(&self, orders: Vec<Value>) {
        if !self.lists.load(Ordering::Relaxed) {
            for o in orders {
                if let Err(why) = self.request(&o) {
                    self.refused(&o["do"], &why);
                }
            }
            return;
        }
        for some in orders.chunks(MOST_AT_ONCE) {
            match self.request(&json!(some)) {
                Ok(v) => v["refused"].as_array().into_iter().flatten().for_each(|r| self.refused(&r["do"], r["why"].as_str().unwrap_or("Glass refused."))),
                Err(why) => self.refused(&some[0]["do"], &why),
            }
        }
    }

    fn request(&self, body: &Value) -> Result<Value, String> {
        let r = self.agent.post(&self.address).config().timeout_global(Some(ANSWER)).build().header("Authorization", &self.auth).send_json(body).map_err(|e| format!("can't reach Glass: {e}"))?;
        let ok = r.status().is_success();
        let v = r.into_body().read_json::<Value>().unwrap_or_default();
        if ok { Ok(v) } else { Err(v["error"].as_str().unwrap_or("Glass refused.").into()) }
    }

    fn refused(&self, what: &Value, why: &str) {
        use std::io::Write;
        let mut out = self.out.lock().unwrap();
        let _ = out.write_all(&say(json!({ "t": "refused", "do": what, "why": why }))).and_then(|()| out.flush());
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
        let resp = agent.post(&address).config().timeout_global(Some(ANSWER)).build().header("Authorization", &auth).send_json(&order).map_err(|e| anyhow!("can't reach Glass on {name}: {e}"))?;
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
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let post = Arc::new(Post { agent, address, auth, out: out.clone(), lists: AtomicBool::new(false) });
    let lists = post.clone();
    // What comes in while a request is under way goes in the next one, all of it together, so
    // a hand moving faster than the network never builds up a queue.
    let (orders, waiting) = std::sync::mpsc::channel::<Value>();
    let sender = post.clone();
    let sending = std::thread::spawn(move || {
        while let Ok(first) = waiting.recv() {
            let now = std::iter::once(first).chain(waiting.try_iter()).collect();
            sender.send(latest(now));
        }
    });
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(order) = serde_json::from_str::<Value>(&line) else { continue };
            if order["do"] == "stop" {
                // Waits for nothing.
                let post = post.clone();
                std::thread::spawn(move || post.send(vec![order]));
            } else {
                let _ = orders.send(order);
            }
        }
        drop(orders);
        let _ = sending.join();
        std::process::exit(0);
    });
    let at = Arc::new(Mutex::new(Instant::now()));
    let mut from = Heard { from: resp.into_body().into_reader(), at: at.clone() };
    let who = name.clone();
    std::thread::spawn(move || {
        while at.lock().unwrap().elapsed() < QUIET {
            std::thread::sleep(Duration::from_millis(500));
        }
        eprintln!("Error: Glass on {who} stopped answering");
        std::process::exit(1);
    });
    let mut len = [0u8; 4];
    let mut body = Vec::new();
    loop {
        from.read_exact(&mut len).map_err(|_| anyhow!("Glass on {name} went away"))?;
        body.resize(u32::from_be_bytes(len) as usize, 0);
        from.read_exact(&mut body).map_err(|_| anyhow!("Glass on {name} went away"))?;
        if body.first() == Some(&JSON) && !lists.lists.load(Ordering::Relaxed) {
            let hello = serde_json::from_slice::<Value>(&body[1..]).unwrap_or_default();
            lists.lists.store(hello["feed"].is_u64(), Ordering::Relaxed);
        }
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
        assert!(input(&serde_json::from_value(json!({ "do": "hold" })).unwrap()).unwrap().is_empty());
        let down: Order = serde_json::from_value(json!({ "do": "down", "x": 0.5, "y": 0.5 })).unwrap();
        assert_eq!(input(&down).unwrap()[1..], [InputEvent::MouseDown { button: 0 }]);
    }

    #[test]
    fn only_the_latest_move_is_sent_and_clicks_keep_their_place() {
        let o = |d: &str, x: u32| json!({ "do": d, "x": x });
        assert_eq!(latest(vec![o("move", 1), o("move", 2), o("down", 2), o("move", 3), o("move", 4), o("up", 4)]), vec![o("move", 2), o("down", 2), o("move", 4), o("up", 4)]);
    }

    #[test]
    fn the_hand_belongs_to_one_stream() {
        take_hand(1);
        assert!(has_hand(1) && !has_hand(2));
        let_go(2);
        assert!(has_hand(1), "another stream can't let go of it");
        take_hand(2);
        drop(Holding(1));
        assert!(has_hand(2) && !has_hand(1));
        drop(Holding(2));
        assert!(!has_hand(2));
    }
}
