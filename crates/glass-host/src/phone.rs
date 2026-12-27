//! The live card for a Claude that reaches this computer through `/mcp` (the phone app, the
//! web): the card itself as an MCP Apps resource, the tools it needs, and `/agent/v1/card`,
//! the WebSocket it opens for live video, Stop, and taking over.
//!
//! Only the resource and the tools are on the listener Funnel publishes (`oauth`). The socket
//! is on Glass's own server alone, and opens for one of the owner's own devices, from a page
//! of Claude's, with a ticket: used once, good for a minute, and handed to the card beside a
//! tool result. All three count. An agent gets tickets too, with its token, so without the
//! page's address it could have its own site, open on the owner's phone, take over. Where the card can't reach it, it asks for small pictures through the chat.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query};
use axum::http::{HeaderMap, Response, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::card::{self, Order};
use crate::grants::{self, Grant};

pub const PATH: &str = "/agent/v1/card";
const URI: &str = "ui://glass/live.html";
const MIME: &str = "text/html;profile=mcp-app";
/// Built from `claude-card/` by `npm run build` there.
const HTML: &str = include_str!("phone.html");
/// Where the card finds its address and ticket in a tool result. Not in the text: the model
/// has no use for it.
const LIVE: &str = "my-mac-live/live";
const TICKET_LASTS: Duration = Duration::from_secs(60);
/// Where Claude serves a connector's cards from, each on a name of its own:
/// https://claude.com/docs/connectors/building/mcp-apps/troubleshooting
const CLAUDES: &str = ".claudemcpcontent.com";
const LONGEST: Duration = Duration::from_secs(4 * 3600);
/// Taking over ends by itself after this long without input.
const FORGOTTEN: Duration = Duration::from_secs(120);
/// Results much larger than this don't reach the card.
const PICTURE_BYTES: usize = 90_000;
const PICTURE_MAX: [u32; 2] = [960, 640];

struct Ticket {
    card: u64,
    grant: String,
    /// Whether the agent may use the computer. If it may only look, so may its card.
    uses: bool,
    until: Instant,
}

static TICKETS: Mutex<Option<HashMap<String, Ticket>>> = Mutex::new(None);
/// The newest card; the ones before it stop. 0 until one is shown.
static NEWEST: AtomicU64 = AtomicU64::new(0);

fn issue(card: u64, g: &Grant) -> String {
    let mut all = TICKETS.lock().unwrap();
    let all = all.get_or_insert_default();
    let now = Instant::now();
    all.retain(|_, t| t.until > now);
    let key = grants::random("");
    all.insert(key.clone(), Ticket { card, grant: g.id.clone(), uses: g.has(grants::USE), until: now + TICKET_LASTS });
    key
}

/// The ticket, which is spent by this.
fn spend(key: &str) -> Option<Ticket> {
    let t = TICKETS.lock().unwrap().as_mut()?.remove(key)?;
    (t.until > Instant::now()).then_some(t)
}

/// Whether a request comes from a page Claude shows cards on. A page can't lie about it.
fn from_claude(headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(|o| o.strip_prefix("https://"))
        .and_then(|h| h.strip_suffix(CLAUDES))
        .is_some_and(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

/// Whether this is the newest card. After Glass restarted, the first to ask is.
fn newest(card: u64) -> bool {
    let _ = NEWEST.compare_exchange(0, card, Ordering::Relaxed, Ordering::Relaxed);
    NEWEST.load(Ordering::Relaxed) == card
}

/// This Glass's own origin as a WebSocket one: `wss://<tailnet name>[:port]`.
fn origin() -> Option<String> {
    let url = crate::status::current()?.url?;
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split('/').next().filter(|h| !h.is_empty())?;
    Some(format!("{}://{host}", if scheme == "http" { "ws" } else { "wss" }))
}

fn live(card: u64, g: &Grant) -> Value {
    // The video shows the whole screen, so an agent kept to some apps gets no ticket: pictures
    // follow its limits.
    let origin = origin().filter(|_| g.apps.is_none());
    json!({ "url": origin.map(|o| format!("{o}{PATH}?ticket={}", issue(card, g))) })
}

// ---- What `/mcp` offers ----

pub const INSTRUCTIONS: &str = "\n- Call `show_my_mac` first, so the person can watch you live in the chat and stop you. \
If a job takes more than a minute or so with nobody at the computer, call `ask_to_keep_awake`.";

fn meta() -> Value {
    json!({ "ui": { "csp": { "connectDomains": origin().into_iter().collect::<Vec<_>>() }, "prefersBorder": false, "preferredDisplayMode": "fullscreen" } })
}

/// The MCP resource methods; `None` for any other method.
pub fn resources(method: &str, params: &Value) -> Option<Result<Value, (i32, &'static str)>> {
    Some(Ok(match method {
        "resources/list" => json!({ "resources": [{ "uri": URI, "name": "My Mac live", "mimeType": MIME, "_meta": meta() }] }),
        "resources/templates/list" => json!({ "resourceTemplates": [] }),
        "resources/read" if params["uri"] == URI => json!({ "contents": [{ "uri": URI, "mimeType": MIME, "text": HTML, "_meta": meta() }] }),
        "resources/read" => return Some(Err((-32002, "Unknown resource"))),
        _ => return None,
    }))
}

pub fn tools(g: &Grant) -> Vec<Value> {
    // For the card alone: an app doesn't offer these to the model.
    let own = |name: &str, what: &str, properties: Value| {
        json!({
            "name": name, "description": format!("Used by the live view itself: {what}. Not for the assistant."),
            "inputSchema": { "type": "object", "properties": properties },
            "annotations": { "readOnlyHint": name != "card_order", "destructiveHint": false, "openWorldHint": false },
            "_meta": { "ui": { "resourceUri": URI, "visibility": ["app"] } },
        })
    };
    let card = json!({ "type": "integer" });
    let mut out = vec![
        json!({
            "name": "show_my_mac", "title": "Show my Mac live",
            "description": "Shows this computer live in the chat, so the person can watch what you do and stop you. Call it once, before you start using it; it keeps showing by itself. You do not get the picture: use screenshot for that.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
            "_meta": { "ui": { "resourceUri": URI }, "ui/resourceUri": URI },
        }),
        own("card_ticket", "to connect again", json!({ "card": card })),
        own("card_picture", "one small picture, where live video can't be reached", json!({ "card": card })),
        own("card_order", "Stop, and No to a question", json!({ "do": { "type": "string", "enum": ["stop", "no"] }, "id": { "type": "integer" } })),
    ];
    if g.has(grants::USE) {
        out.push(json!({
            "name": "ask_to_keep_awake", "title": "Ask to keep the computer awake",
            "description": "A computer left alone locks its screen, sometimes after a minute, and you can't unlock it. This asks the person to keep it on for the time your job needs. It answers at once: carry on meanwhile, and call it again with the same minutes to hear what they said. Ask for as little as the job needs.",
            "inputSchema": { "type": "object", "properties": {
                "minutes": { "type": "integer", "minimum": crate::awake::SHORTEST, "maximum": crate::awake::LONGEST },
                "why": { "type": "string", "description": "The job, in a few words." },
            }, "required": ["minutes", "why"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false },
        }));
    }
    out
}

fn said(text: impl Into<String>) -> Value {
    json!({ "content": [crate::mcp::text(text.into())] })
}

/// A tool of the card's, or `None` when `name` isn't one.
pub async fn call(g: &Grant, name: &str, args: &Value) -> Option<Result<Value, String>> {
    Some(match name {
        "show_my_mac" => show(g).await,
        "card_ticket" => match args["card"].as_u64() {
            Some(card) if newest(card) => Ok(json!({ "content": [], "structuredContent": live(card, g) })),
            _ => Ok(json!({ "content": [], "structuredContent": { "moved": true } })),
        },
        "card_picture" => match args["card"].as_u64() {
            Some(card) if newest(card) => picture(g).await.map(|v| json!({ "content": [], "structuredContent": v })),
            _ => Ok(json!({ "content": [], "structuredContent": { "moved": true } })),
        },
        "card_order" => match serde_json::from_value::<Order>(args.clone()) {
            Ok(o @ (Order::Stop | Order::No { .. })) => orders(o).await.map(|_| json!({ "content": [], "structuredContent": { "ok": true } })),
            _ => Err("Only stop and no can be asked for here.".into()),
        },
        "ask_to_keep_awake" if g.has(grants::USE) => {
            let minutes = args["minutes"].as_u64().and_then(|m| u32::try_from(m).ok()).unwrap_or(30);
            let order = Order::Awake { minutes, why: args["why"].as_str().unwrap_or("").into() };
            orders(order).await.map(|v| said(match v["awake"].as_str() {
                Some("on") => "The screen stays on for that long.",
                Some("asked") => "Asked. The person answers in Glass. Carry on meanwhile, and call this again to hear what they said.",
                Some("waiting") => "The person hasn't answered yet. Carry on meanwhile.",
                _ => "The person said no. Don't ask again now; the screen may lock when the computer is left alone.",
            }))
        }
        _ => return None,
    })
}

async fn locked() -> bool {
    tokio::task::spawn_blocking(crate::unlock::locked).await.unwrap_or(false)
}

const LOCKED: &str = "The screen is locked, and you can't unlock it. Ask the person to unlock it, then try again.";

/// Why a step wouldn't get anywhere now, before it's tried.
pub async fn in_the_way(tool: &str) -> Option<String> {
    let asks = matches!(tool, "confirm" | "request_help" | "check_answer");
    (!asks && !crate::mcp::looks_only(tool) && locked().await).then(|| LOCKED.into())
}

async fn orders(o: Order) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || card::carry_out(o)).await.map_err(|e| e.to_string())?
}

async fn show(g: &Grant) -> Result<Value, String> {
    let mut id = [0u8; 8];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut id);
    // Whole in JavaScript, and never 0.
    let card = (u64::from_le_bytes(id) >> 12) | 1;
    NEWEST.store(card, Ordering::Relaxed);
    let name = crate::oauth::machine_name();
    let how = if locked().await {
        LOCKED
    } else if crate::computer::status().stopped {
        "The person has stopped you here: ask before going on, and they can allow it again in Glass."
    } else {
        "If you're told the person stopped you, don't carry on: ask here what they want."
    };
    let mut out = said(format!("{name} is live for the person to watch, beside the chat or in it. {how}"));
    out["structuredContent"] = json!({ "machine": name, "card": card });
    out["_meta"] = json!({ LIVE: live(card, g) });
    Ok(out)
}

/// How things stand and, unless agents are held, a picture small enough for a tool result. It
/// leaves this computer the way a screenshot does, so the same rules apply to it.
async fn picture(g: &Grant) -> Result<Value, String> {
    let status = crate::computer::status();
    let mut out = card::screen().await;
    out["status"] = json!(status);
    out["asks"] = json!(card::asks());
    if status.stopped || status.paused {
        return Ok(out);
    }
    match grants::ACTOR.scope(grants::Actor::Agent(g.clone()), async { crate::computer::screen_visible() }).await {
        Ok(()) => {}
        Err(why) => {
            out["why"] = json!(why.0);
            return Ok(out);
        }
    }
    let shared = crate::server::shared().ok_or("Glass isn't ready")?;
    let id = crate::computer::main_display().await.map_err(|e| e.0)?;
    let jpeg = tokio::task::spawn_blocking(move || shared.video.picture(id, PICTURE_MAX).and_then(|f| small(&f))).await.map_err(|e| e.to_string())?;
    if jpeg.is_some() {
        note_watching(g);
    }
    out["jpeg"] = json!(jpeg);
    Ok(out)
}

fn small(f: &crate::lossless::RawFrame) -> Option<String> {
    let rgb: Vec<u8> = f.bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    for quality in [60, 40, 20] {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode(&rgb, f.width as u32, f.height as u32, image::ExtendedColorType::Rgb8)
            .ok()?;
        if jpeg.len() <= PICTURE_BYTES || quality == 20 {
            return Some(base64::engine::general_purpose::STANDARD.encode(jpeg));
        }
    }
    None
}

/// The audit log hears once a minute that the chat is getting pictures, not three times a second.
fn note_watching(g: &Grant) {
    static AT: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let mut at = AT.lock().unwrap();
    if at.as_ref().is_some_and(|(id, t)| *id == g.id && t.elapsed() < Duration::from_secs(60)) {
        return;
    }
    *at = Some((g.id.clone(), Instant::now()));
    grants::audit(g, "live pictures", "to the card in the chat", None, true);
}

// ---- The socket ----

pub fn routes() -> axum::Router {
    axum::Router::new().route(PATH, get(open))
}

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    ticket: String,
}

async fn open(peer: ConnectInfo<SocketAddr>, headers: HeaderMap, Query(asked): Query<Asked>, ws: WebSocketUpgrade) -> Response<Body> {
    let refuse = |why: &str| (StatusCode::FORBIDDEN, Json(json!({ "error": why }))).into_response();
    // The device first, so a ticket that leaked isn't spent (or tried out) by someone else.
    if !crate::forward::is_owner(peer.0.ip(), &headers).await {
        return refuse("owner only");
    }
    if !from_claude(&headers) {
        return refuse("only the card in Claude");
    }
    let Some(ticket) = spend(&asked.ticket) else { return refuse("that ticket was used or is too old") };
    ws.max_message_size(8192).on_upgrade(move |ws| serve(ws, ticket))
}

/// What the card sends.
#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Said {
    /// Whether the card is on screen: no video is sent while it isn't.
    Watch { on: bool },
    Stop,
    No { id: u64 },
    /// They did what Claude asked for help with.
    Done { id: u64 },
    Control { on: bool },
    Click { x: f32, y: f32, #[serde(default)] button: String, #[serde(default)] clicks: u8 },
    Move { x: f32, y: f32 },
    Down { x: f32, y: f32, #[serde(default)] button: String },
    Up { x: f32, y: f32, #[serde(default)] button: String },
    Scroll { x: f32, y: f32, dx: f32, dy: f32 },
    Text { text: String },
    Key { key: String, #[serde(default)] cmd: bool, #[serde(default)] ctrl: bool, #[serde(default)] alt: bool, #[serde(default)] shift: bool },
}

/// The person's own input, for the ones that are.
fn input(said: Said) -> Option<Order> {
    Some(match said {
        Said::Click { x, y, button, clicks } if x.is_finite() && y.is_finite() => Order::Click { x, y, right: button == "right", double: clicks == 2 },
        Said::Move { x, y } if x.is_finite() && y.is_finite() => Order::Move { x, y },
        Said::Down { x, y, button } if x.is_finite() && y.is_finite() => Order::Down { x, y, right: button == "right" },
        Said::Up { x, y, button } if x.is_finite() && y.is_finite() => Order::Up { x, y, right: button == "right" },
        Said::Scroll { x, y, dx, dy } if [x, y, dx, dy].iter().all(|v| v.is_finite()) => {
            Order::Scroll { x, y, dx: dx.clamp(-2000.0, 2000.0), dy: dy.clamp(-2000.0, 2000.0) }
        }
        Said::Text { text } if !text.is_empty() => Order::Text { text },
        Said::Key { key, cmd, ctrl, alt, shift } => {
            let key = match key.as_str() {
                "Enter" => "return".into(),
                "Delete" => "forwarddelete".into(),
                "Backspace" | "Tab" | "Escape" | "Home" | "End" | "PageUp" | "PageDown" => key.to_ascii_lowercase(),
                "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" => key["Arrow".len()..].to_ascii_lowercase(),
                " " => "space".into(),
                k if k.len() == 1 && (k.as_bytes()[0].is_ascii_alphanumeric() || "-=,./;'[]\\`".contains(k)) => k.to_ascii_lowercase(),
                k if k.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n)) => k.to_ascii_lowercase(),
                _ => return None,
            };
            let held = [(cmd, "cmd"), (ctrl, "ctrl"), (alt, "alt"), (shift, "shift")];
            let keys: Vec<&str> = held.iter().filter(|(on, _)| *on).map(|(_, k)| *k).chain([key.as_str()]).collect();
            Order::Keys { keys: keys.join("+") }
        }
        _ => return None,
    })
}

/// A part of the stream as the card takes it: JSON as text, video as 1 and then the picture.
fn message(part: Bytes) -> Option<Message> {
    match *part.get(4)? {
        card::JSON => Some(Message::Text(String::from_utf8(part[5..].to_vec()).ok()?.into())),
        _ => {
            let mut b = part[4..].to_vec();
            b[0] = 1;
            Some(Message::Binary(b.into()))
        }
    }
}

/// Ends the stream when dropped: with it go the capture and the screen it keeps on.
struct Watching(tokio::task::JoinHandle<()>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn serve(ws: WebSocket, ticket: Ticket) {
    let Ticket { card, grant, uses, .. } = ticket;
    let Some(shared) = crate::server::shared() else { return };
    let (mut sink, mut from) = ws.split();
    let (tx, mut rx) = mpsc::channel::<Bytes>(card::WAITING);
    let (bye, mut byes) = mpsc::channel::<(u16, &'static str)>(1);
    // On its own, so a slow link never holds up a Stop coming the other way.
    let sending = tokio::spawn(async move {
        loop {
            let m = tokio::select! {
                biased;
                Some((code, reason)) = byes.recv() => {
                    let _ = sink.send(Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
                    return;
                }
                part = rx.recv() => match part {
                    Some(p) => p,
                    None => return,
                },
            };
            if let Some(m) = message(m)
                && sink.send(m).await.is_err()
            {
                return;
            }
        }
    });
    let say = |v: Value| tx.send(card::say(v));
    let started = Instant::now();
    let mut watching: Option<Watching> = None;
    let feed = card::new_feed();
    let mut control: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let _ = say(json!({ "t": "mode", "video": true })).await;
    let end = loop {
        let m = tokio::select! {
            _ = tick.tick() => {
                if sending.is_finished() {
                    break None;
                }
                if !newest(card) {
                    break Some((4001, "newer card"));
                }
                // Revoked, or agents turned off: the card goes with it.
                if started.elapsed() > LONGEST || !grants::live_now(&grant) {
                    break Some((4000, "ended"));
                }
                if let Some(used) = control {
                    if used.elapsed() > FORGOTTEN {
                        control = None;
                        let _ = orders(Order::LetGo { feed }).await;
                        let _ = say(json!({ "t": "control", "on": false })).await;
                    } else {
                        let _ = orders(Order::Hold { feed: Some(feed) }).await;
                    }
                }
                continue;
            }
            m = from.next() => match m {
                Some(Ok(Message::Text(m))) => m,
                Some(Ok(Message::Close(_)) | Err(_)) | None => break None,
                Some(Ok(_)) => continue,
            },
        };
        let Ok(m) = serde_json::from_str::<Said>(&m) else { continue };
        let (what, order) = match m {
            Said::Watch { on: true } => {
                if watching.is_none() {
                    watching = Some(Watching(tokio::spawn(card::feed(tx.clone(), shared.clone(), feed))));
                }
                continue;
            }
            Said::Watch { on: false } => {
                watching = None;
                control = None;
                continue;
            }
            Said::Control { on: true } if !uses => {
                let _ = say(json!({ "t": "refused", "do": "control", "why": "This agent may only look. Take over in Glass." })).await;
                continue;
            }
            Said::Control { on } => {
                control = on.then(Instant::now);
                let _ = say(json!({ "t": "control", "on": on })).await;
                ("hold", if on { Order::Hold { feed: Some(feed) } } else { Order::LetGo { feed } })
            }
            Said::Stop => ("stop", Order::Stop),
            Said::No { id } => ("no", Order::No { id }),
            Said::Done { id } => ("done", Order::Done { id }),
            other => match input(other) {
                Some(o) if control.is_some() => {
                    control = Some(Instant::now());
                    // A click here can't be told from an agent's, so it doesn't say yes in Glass.
                    crate::gate::acted();
                    ("input", o)
                }
                _ => continue,
            },
        };
        if let Err(why) = orders(order).await {
            let _ = say(json!({ "t": "refused", "do": what, "why": why })).await;
        }
    };
    drop(watching);
    // The stream lets go too, where there was one.
    let _ = orders(Order::LetGo { feed }).await;
    if let Some(end) = end {
        let _ = bye.send(end).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), sending).await;
    } else {
        sending.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_opens_one_card_once() {
        let mut g = Grant::for_test(None);
        let key = issue(7, &g);
        assert_ne!(key, issue(7, &g));
        assert!(spend("nope").is_none());
        assert!(spend(&key).is_some_and(|t| t.card == 7 && t.grant == g.id && t.uses));
        assert!(spend(&key).is_none(), "used");
        g.scopes = vec![grants::VIEW.into()];
        assert!(spend(&issue(7, &g)).is_some_and(|t| !t.uses), "may only look");
        let old = issue(7, &g);
        TICKETS.lock().unwrap().as_mut().unwrap().get_mut(&old).unwrap().until = Instant::now() - Duration::from_secs(1);
        assert!(spend(&old).is_none(), "too old");
    }

    #[test]
    fn an_agent_kept_to_some_apps_gets_no_video() {
        assert!(live(7, &Grant::for_test(Some(vec!["com.example.app".into()])))["url"].is_null());
    }

    #[test]
    fn only_claudes_own_pages_open_the_socket() {
        let from = |origin: &str| from_claude(&HeaderMap::from_iter([(header::ORIGIN, origin.parse().unwrap())]));
        assert!(from("https://c3d80a4ed901ee05b21755a88273b4a4.claudemcpcontent.com"));
        for no in ["https://elsewhere.example", "null", "http://a.claudemcpcontent.com", "https://claudemcpcontent.com", "https://.claudemcpcontent.com",
            "https://a.claudemcpcontent.com.evil.example", "https://evil.example/.claudemcpcontent.com", "https://aclaudemcpcontent.com", "https://a.claudemcpcontent.com:8443"] {
            assert!(!from(no), "{no}");
        }
        assert!(!from_claude(&HeaderMap::new()), "not a browser");
    }

    #[test]
    fn the_card_cannot_say_yes_or_undo_a_stop() {
        for m in [r#"{"t":"yes","id":1}"#, r#"{"t":"allow"}"#, r#"{"t":"resume"}"#, r#"{"t":"awake","minutes":60}"#] {
            assert!(serde_json::from_str::<Said>(m).is_err(), "{m}");
        }
    }

    #[test]
    fn keys_and_clicks_become_orders() {
        let order = |m: &str| input(serde_json::from_str(m).unwrap());
        assert!(matches!(order(r#"{"t":"key","key":"ArrowLeft","cmd":true,"shift":true}"#), Some(Order::Keys { keys }) if keys == "cmd+shift+left"));
        assert!(matches!(order(r#"{"t":"click","x":0.5,"y":0.5,"button":"right","clicks":1}"#), Some(Order::Click { right: true, double: false, .. })));
        assert!(order(r#"{"t":"key","key":"é"}"#).is_none() && order(r#"{"t":"key","key":"F13"}"#).is_none());
        for (key, name) in [("Delete", "forwarddelete"), ("Backspace", "backspace"), ("F5", "f5"), (",", ","), ("\\\\", "\\")] {
            let Some(Order::Keys { keys }) = order(&format!(r#"{{"t":"key","key":"{key}"}}"#)) else { panic!("{key}") };
            assert!(keys == name && crate::keys::combo(&keys).is_ok(), "{key}: {keys}");
        }
        assert!(order(r#"{"t":"stop"}"#).is_none(), "handled before, held or not");
    }

    #[test]
    fn the_model_is_not_offered_the_cards_own_tools() {
        for t in tools(&Grant::for_test(None)) {
            let own = t["name"].as_str().unwrap().starts_with("card_");
            assert_eq!(t["_meta"]["ui"]["visibility"] == json!(["app"]), own, "{}", t["name"]);
        }
        assert!(HTML.contains("<canvas"));
    }

    #[test]
    fn pictures_fit_a_tool_result() {
        let (w, h) = (960, 600);
        let mut n = 1u32;
        let bgra = (0..w * h * 4).map(|_| { n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (n >> 24) as u8 / 4 }).collect();
        let s = small(&crate::lossless::RawFrame { width: w, height: h, bgra, capture_us: 0 }).unwrap();
        assert!(s.len() < 200_000, "{}", s.len());
    }
}
