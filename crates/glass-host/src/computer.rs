//! Agents driving this computer: screenshots, pointer and keyboard, waiting for the screen,
//! and asking the person for help or a yes/no. Owner-only HTTP at `/agent/v1/*` (an owner
//! tailnet device, or the token as a bearer header); `glass mcp` wraps it for MCP clients.
//!
//! Everything an agent does is shown to the people viewing: an "agent working" banner with
//! Pause and Stop, a marker where it points, and its questions as cards to answer.
//! Paused, actions wait; stopped, they're refused until the owner allows it again.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Response, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use base64::Engine;
use glass_proto::InputEvent;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tracing::info;

use crate::control::ServerMsg;
use crate::media::DisplayInfo;

/// Screenshot size when the agent doesn't ask for one (what computer-use models expect).
pub const DEFAULT_MAX: [u32; 2] = [1280, 800];
/// The largest screenshot an agent can ask for.
const LARGEST: u32 = 2560;
/// How long a paused agent's action waits before giving up.
const PAUSE_WAIT: Duration = Duration::from_secs(600);
/// How long a question waits for the person.
const ASK_WAIT: Duration = Duration::from_secs(1800);

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Default)]
pub struct Status {
    pub paused: bool,
    pub stopped: bool,
}

struct Ask {
    kind: &'static str,
    text: String,
    /// Answers to pick from (the number an agent's sign-in page shows, among others).
    choices: Option<Vec<String>>,
    reply: oneshot::Sender<Answer>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Answer {
    pub ok: bool,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Default)]
struct State {
    status: Status,
    /// Size of each agent's last screenshot of each display: its x, y are in those pixels.
    sizes: HashMap<(String, u32), (u32, u32)>,
    asks: HashMap<u64, Ask>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap().get_or_insert_with(|| State { status: saved_status(), ..Default::default() }))
}

/// Stop and Pause outlast a restart (an update, a crash): a stopped agent stays stopped.
fn status_path() -> std::path::PathBuf {
    crate::config_dir().join("agent-status.json")
}

fn saved_status() -> Status {
    parse_status(std::fs::read(status_path()))
}

/// The saved status. None saved: agents may act. One that can't be read may have said stop,
/// so it counts as stopped until the owner allows agents again.
fn parse_status(saved: std::io::Result<Vec<u8>>) -> Status {
    let stopped = Status { paused: false, stopped: true };
    let bytes = match saved {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Status::default(),
        Err(_) => return stopped,
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if v.is_object() => {
            let stop = v["stopped"] == true;
            Status { paused: !stop && v["paused"] == true, stopped: stop }
        }
        _ => stopped,
    }
}

/// Written aside and moved in, so a crash can't leave half a file.
fn save_status(status: Status) {
    let path = status_path();
    let tmp = path.with_extension("json.tmp");
    let saved = std::fs::write(&tmp, json!({ "paused": status.paused, "stopped": status.stopped }).to_string()).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = saved {
        tracing::warn!("agent: can't save the status: {e}");
    }
}

/// What the owner's `op` makes of `status`, and whether agents get a fresh hour; `None` for
/// an op there's no such thing as. Stopped stays stopped until `allow`.
fn next_status(status: Status, op: &str) -> Option<(Status, bool)> {
    Some(match op {
        "pause" if status.stopped => (status, false),
        "pause" => (Status { paused: true, stopped: false }, false),
        // Resuming also gives agents over their hourly limit a fresh hour.
        "resume" if status.stopped || !status.paused => (status, false),
        "resume" => (Status::default(), true),
        "stop" => (Status { paused: false, stopped: true }, false),
        "allow" => (Status::default(), status != Status::default()),
        _ => return None,
    })
}

/// A question's id: random, so one asked before a restart never matches one after.
fn new_ask_id() -> u64 {
    let mut b = [0u8; 8];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("random");
    // Within what JavaScript numbers hold exactly.
    (u64::from_le_bytes(b) >> 12).max(1)
}

fn broadcast(msg: ServerMsg) {
    if let Some(shared) = crate::server::shared() {
        let _ = shared.events.send(msg);
    }
}

/// What a viewer who just joined needs: the status, and questions waiting for an answer.
pub fn snapshot() -> Vec<ServerMsg> {
    with(|s| {
        let mut out = Vec::new();
        if s.status != Status::default() {
            out.push(ServerMsg::AgentStatus { status: s.status });
        }
        let mut asks: Vec<_> = s.asks.iter().collect();
        asks.sort_by_key(|(id, _)| **id);
        for (id, a) in asks {
            out.push(ServerMsg::AgentAsk { id: *id, kind: a.kind, text: a.text.clone(), choices: a.choices.clone() });
        }
        out
    })
}

/// Someone connected through a link (not the owner).
pub fn guest_connected() -> bool {
    crate::viewers::subscribe().borrow().iter().any(|v| matches!(v.how, crate::viewers::How::Guest))
}

/// The owner, from a viewer: `pause`, `resume`, `stop` or `allow` (after a stop).
pub fn control(op: &str) {
    let status = with(|s| {
        let (status, fresh_hour) = next_status(s.status, op)?;
        s.status = status;
        if op == "stop" {
            crate::gate::stopped();
            // Nobody's waiting on answers from an agent that's been stopped.
            // (Agents asking to be let in are a separate matter: they stay.)
            let ids: Vec<u64> = s.asks.iter().filter(|(_, a)| a.kind != "consent").map(|(id, _)| *id).collect();
            for id in ids {
                if let Some(ask) = s.asks.remove(&id) {
                    let _ = ask.reply.send(Answer { ok: false, note: Some("stopped by the user".into()) });
                    broadcast(ServerMsg::AgentAnswered { id });
                }
            }
        }
        if fresh_hour {
            crate::grants::reset_budgets();
        }
        // Under the lock: two changes at once are saved in the order they happened.
        save_status(status);
        Some(status)
    });
    let Some(status) = status else { return };
    info!("agent: {op} (by the owner)");
    crate::testmode::record("agent", json!({ "op": op }));
    broadcast(ServerMsg::AgentStatus { status });
}

pub fn status() -> Status {
    with(|s| s.status)
}

/// Questions waiting for the owner, oldest first.
pub fn asks() -> Vec<Value> {
    with(|s| {
        let mut asks: Vec<_> = s
            .asks
            .iter()
            .map(|(id, a)| json!({ "id": id, "kind": a.kind, "text": a.text, "choices": a.choices }))
            .collect();
        asks.sort_by_key(|a| a["id"].as_u64());
        asks
    })
}

/// The owner answered a question on this computer (the Glass app, the CLI).
pub fn answer(id: u64, answer: Answer) {
    answer_from(id, answer, true);
}

/// When an agent under a grant last acted (ms since the epoch).
static AGENT_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// An answer, from a viewer on this computer itself (`local`) or elsewhere. Letting an agent
/// in is refused when the answer could have come from an agent: from this computer's own
/// screen while an agent is acting or just acted, or while a guest is connected.
pub fn answer_from(id: u64, mut answer: Answer, local: bool) {
    let consent = with(|s| s.asks.get(&id).is_some_and(|a| a.kind == "consent"));
    if consent && answer.ok {
        let agent_busy = epoch_ms().saturating_sub(AGENT_AT.load(std::sync::atomic::Ordering::Relaxed)) < 10_000;
        let why = if local && agent_busy {
            Some("it came from this computer's own screen while an agent was working")
        } else if guest_connected() {
            Some("a guest is connected")
        } else {
            None
        };
        if let Some(why) = why {
            tracing::warn!("agent: consent {id} denied: {why}");
            crate::push::activity("An agent's request was denied", &format!("Approving it was refused because {why}. Try again."), "agent-consent");
            answer = Answer { ok: false, note: None };
        }
    }
    if answer.ok && local && crate::gate::may_be_its_own(id) {
        // Up again for a viewer that took it down, to be answered in a moment.
        tracing::warn!("agent: a yes to {id} came right after an agent's own click: not taken");
        for m in snapshot().into_iter().filter(|m| matches!(m, ServerMsg::AgentAsk { id: i, .. } if *i == id)) {
            broadcast(m);
        }
        return;
    }
    if let Some(ask) = with(|s| s.asks.remove(&id)) {
        info!("agent: question {id} answered ({})", if answer.ok { "yes/done" } else { "no" });
        if ask.kind == "help" && answer.ok {
            HANDED_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
        }
        let _ = ask.reply.send(answer);
        broadcast(ServerMsg::AgentAnswered { id });
    }
}

#[derive(Debug)]
pub struct Refused(pub String);

/// When a person last clicked, typed or scrolled from a viewer (ms since the epoch).
static HUMAN_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// An agent waits this long after a person last used the computer.
const HUMAN_QUIET: Duration = Duration::from_secs(5);

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A person used the computer from a viewer (a click, a key or a scroll; not just moving
/// the pointer): agents hold off until they've been quiet for a few seconds.
pub fn human_input() {
    HUMAN_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
}

fn human_busy() -> bool {
    epoch_ms().saturating_sub(HUMAN_AT.load(std::sync::atomic::Ordering::Relaxed)) < HUMAN_QUIET.as_millis() as u64
        || crate::grants::local_input_recent()
}

// ---- Looking again after a person used the computer ----
//
// An agent plans from what it last saw. Once a person has used the computer, that plan is about
// a screen that's gone: what's left of it is refused, and the agent looks and plans again.

/// When a person last acted other than from a viewer: at the computer itself, or through a card
/// that only takes whole clicks (ms since the epoch).
static ALSO_HUMAN_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// When a person last said they're done with what an agent asked them to do.
static HANDED_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A click or key of the person's own that came in as an action.
fn also_human() {
    ALSO_HUMAN_AT.fetch_max(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
}

/// When a person last used the computer, however they did.
fn person_at() -> u64 {
    // Tests say themselves when a person did something: whoever uses this computer meanwhile isn't it.
    if let Some(age) = crate::grants::local_input_age().filter(|_| !cfg!(test)) {
        ALSO_HUMAN_AT.fetch_max(epoch_ms().saturating_sub((age * 1000.0) as u64), std::sync::atomic::Ordering::Relaxed);
    }
    let at = |a: &std::sync::atomic::AtomicU64| a.load(std::sync::atomic::Ordering::Relaxed);
    at(&HUMAN_AT).max(at(&ALSO_HUMAN_AT))
}

/// What an action is part of.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Part {
    /// The agent: its grant's id, or `own:` and its run of `glass mcp`. Not known: nothing is checked.
    pub who: String,
    /// Nothing in the same call acted before it.
    pub first: bool,
    /// One of several steps: the agent sees what they show only once they're all done.
    pub batch: bool,
    /// From one of Glass's own chats, where the person's yes to a step comes before this and may
    /// be a click on this very computer.
    pub chat: bool,
    /// The agent looked or acted here before this, as far as whoever sends it knows.
    pub before: bool,
    /// When it was sent, by this computer's clock (ms since the epoch).
    pub at: Option<u64>,
}

/// A step that took longer than this to get here was held up on the way: the agent has been told
/// that there was no answer, and the screen may be another one by now.
const TOO_LATE: Duration = Duration::from_secs(12);

fn too_late(sent: Option<u64>, now: u64) -> bool {
    sent.is_some_and(|at| now.saturating_sub(at) > TOO_LATE.as_millis() as u64)
}

/// Whether something made at `at` (seconds since the epoch) is from before Glass started: what an
/// agent did before then isn't known here any more.
pub(crate) fn before_start(at: u64) -> bool {
    at < STARTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// When Glass started (seconds since the epoch).
static STARTED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The step being taken: who takes it, and whether it needs no look first.
#[derive(Clone)]
struct Step {
    who: String,
    starts: bool,
    /// See [`Part::before`].
    before: bool,
    /// When it got here (ms since the epoch), for an action.
    came: Option<u64>,
}

tokio::task_local! {
    static STEP: Option<Step>;
}

/// When each agent last looked at the screen, or acted (ms since the epoch).
static SEEN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

fn seen<R>(f: impl FnOnce(&mut HashMap<String, u64>) -> R) -> R {
    let mut s = SEEN.lock().unwrap();
    let map = s.get_or_insert_with(HashMap::new);
    if map.len() > 200 {
        let old = epoch_ms().saturating_sub(24 * 3600 * 1000);
        map.retain(|_, at| *at > old);
    }
    f(map)
}

/// The agent knows the screen as it was at `at`.
pub(crate) fn saw(who: &str, at: u64) {
    seen(|s| {
        let was = s.entry(who.into()).or_default();
        *was = at.max(*was);
    });
}

/// Whether an agent that last saw the screen at `seen` has to look before it goes on. A step
/// that `starts` something of its own (opening an app) needn't, except after a handover.
fn must_look(seen: Option<u64>, person: u64, handed: u64, starts: bool) -> bool {
    // One that hasn't done anything yet has no old plan.
    seen.is_some_and(|seen| handed > seen || (person > seen && !starts))
}

const RESTARTED: &str = "Glass restarted since you last looked, so this didn't run, and what you planned may be out of date. \
Look (screenshot or snapshot), then go on from what's there now. Don't repeat what's already done.";

const LOOK_AGAIN: &str = "The person used the computer since you last looked, so this didn't run. What you planned was for the screen as it was. \
Look (screenshot or snapshot), then go on from what's there now, toward what they asked for. Don't repeat what's already done, or undo what they did.";

/// Refuses a step planned before a person used the computer.
fn up_to_date() -> Result<(), Refused> {
    let Ok(Some(step)) = STEP.try_with(Clone::clone) else { return Ok(()) };
    let known = seen(|s| s.get(&step.who).copied());
    if known.is_none() && step.before && !step.starts {
        return Err(Refused(RESTARTED.into()));
    }
    // Held here for long, while its agent gave up on it and went on.
    if too_late(step.came, epoch_ms()) && known > step.came {
        return Err(Refused("You did something else since you sent this, so it didn't run.".into()));
    }
    let (person, handed) = (person_at(), HANDED_AT.load(std::sync::atomic::Ordering::Relaxed));
    if must_look(known, person, handed, step.starts) {
        return Err(Refused(LOOK_AGAIN.into()));
    }
    saw(&step.who, epoch_ms());
    Ok(())
}

/// Runs `f` as a step of `who`'s.
pub(crate) async fn as_step<T>(who: &str, starts: bool, before: bool, f: impl Future<Output = T>) -> T {
    STEP.scope(Some(Step { who: who.into(), starts, before, came: None }), f).await
}

/// [`may_act`] for a step the person said yes to: they may have used this computer to say so, and
/// what the step acts on is compared with what they saw.
pub(crate) async fn may_act_on_a_yes() -> Result<(), Refused> {
    STEP.scope(None, may_act(false)).await
}

/// Runs an action as `part` of what an agent does, and notes that it looked.
pub(crate) async fn act_in<F: Future<Output = Result<Value, Refused>>>(part: Part, action: Action, run: impl FnOnce(Action) -> F) -> Result<Value, Refused> {
    if part.who.is_empty() {
        return run(action).await;
    }
    let at = epoch_ms();
    let touches = action.touches();
    if touches && too_late(part.at, at) {
        return Err(Refused("This took too long to get here, so it didn't run. Look at the screen, then go on from there.".into()));
    }
    let looks = matches!(action, Action::Screenshot { .. } | Action::Snapshot { .. }) && !part.batch;
    // Asked for help before anything else, it still has to look after it.
    if !action.touches() && !part.before {
        seen(|s| *s.entry(part.who.clone()).or_insert(at));
    }
    let starts = part.first && (part.chat || matches!(action, Action::Open { .. }));
    let step = Step { who: part.who.clone(), starts, before: part.before, came: Some(at) };
    let result = STEP.scope(Some(step), run(action)).await;
    if looks && result.is_ok() {
        saw(&part.who, at);
    }
    // A command, say, which needs no look first: from here on, what this agent does is known.
    if touches && !part.before && result.is_ok() {
        seen(|s| *s.entry(part.who.clone()).or_insert(at));
    }
    result
}

/// How long an agent from another device waits while paused or while the person uses the
/// computer, before it's told to try again (its request can't stay open for long).
const AGENT_HOLD: Duration = Duration::from_secs(20);

/// Waits while paused or while a person is using the computer (just looking doesn't wait
/// for them); refuses when stopped.
pub(crate) async fn may_act(look: bool) -> Result<(), Refused> {
    // Screenshots taken from the stream (Windows) need the pointer in it.
    crate::cursor::agent_acted();
    let start = Instant::now();
    let hold = if matches!(crate::grants::current(), crate::grants::Actor::Agent(_)) { AGENT_HOLD } else { PAUSE_WAIT };
    let mut said = false;
    loop {
        let status = with(|s| s.status);
        if status.stopped {
            return Err(Refused(
                "The user stopped the agent. Don't continue; tell them what you were doing.".into(),
            ));
        }
        // Revoked while this waited (or just now): looking goes no further either.
        crate::grants::check_live().map_err(Refused)?;
        let busy = !look && human_busy();
        if !status.paused && !busy {
            return if look { Ok(()) } else { up_to_date() };
        }
        if busy && !said {
            said = true;
            announce("waiting", "while you use the computer".into(), None);
        }
        if start.elapsed() > hold {
            return Err(Refused(if status.paused {
                "The user paused agents. Try again in a minute, or wait for them to resume.".into()
            } else {
                "The person is using the computer right now. Try again in a minute.".into()
            }));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

fn shared() -> Result<std::sync::Arc<crate::server::Shared>, Refused> {
    crate::server::shared().ok_or_else(|| Refused("Glass isn't ready".into()))
}

async fn displays() -> Result<Vec<DisplayInfo>, Refused> {
    let shared = shared()?;
    tokio::task::spawn_blocking(move || shared.video.displays())
        .await
        .map_err(|e| Refused(e.to_string()))?
        .map_err(|e| Refused(format!("{e:#}")))
}

/// The display meant: `id`, or the main one.
async fn display(id: Option<u32>) -> Result<DisplayInfo, Refused> {
    let all = displays().await?;
    match id {
        Some(id) => all.into_iter().find(|d| d.id == id).ok_or_else(|| Refused(format!("no display {id}"))),
        None => all.iter().find(|d| d.main).or(all.first()).cloned().ok_or_else(|| Refused("no displays".into())),
    }
}

/// The main display's id.
pub(crate) async fn main_display() -> Result<u32, Refused> {
    Ok(display(None).await?.id)
}

/// The size of this agent's last screenshot of `d` (or of a default-sized one).
fn shot_size(d: &DisplayInfo) -> (u32, u32) {
    with(|s| s.sizes.get(&(asker(), d.id)).copied()).unwrap_or_else(|| {
        let (w, h) = crate::thumbs::fit(d.width as usize, d.height as usize, DEFAULT_MAX);
        (w as u32, h as u32)
    })
}

/// `x`, `y` in the pixels of the last screenshot of `d` (or of a default-sized one), as 0..1.
fn normalize(d: &DisplayInfo, x: f64, y: f64) -> (f32, f32) {
    let (w, h) = shot_size(d);
    ((x / w.max(1) as f64).clamp(0.0, 1.0) as f32, (y / h.max(1) as f64).clamp(0.0, 1.0) as f32)
}

/// A global point (in points) as the display it's on, where it is in the pixels of this
/// agent's latest screenshot of that display, and where as 0..1.
pub(crate) async fn locate(x: f64, y: f64) -> Option<(u32, f64, f64, f32, f32)> {
    let all = displays().await.ok()?;
    let d = all.iter().find(|d| x >= d.x && y >= d.y && x < d.x + d.points_width && y < d.y + d.points_height)?;
    let (w, h) = shot_size(d);
    let (nx, ny) = ((x - d.x) / d.points_width.max(1.0), (y - d.y) / d.points_height.max(1.0));
    Some((d.id, nx * w as f64, ny * h as f64, nx as f32, ny as f32))
}

/// A point in the pixels of the latest screenshot of display `id`, as a global point.
pub(crate) async fn global(id: Option<u32>, x: f64, y: f64) -> Option<(f64, f64)> {
    let d = display(id).await.ok()?;
    let (nx, ny) = normalize(&d, x, y);
    Some((d.x + nx as f64 * d.points_width, d.y + ny as f64 * d.points_height))
}

/// How many displays there are (0 when that can't be told).
pub(crate) async fn display_count() -> usize {
    displays().await.map_or(0, |d| d.len())
}

/// `locate` for many points at once: the displays are read once.
pub(crate) async fn locator() -> impl Fn(f64, f64) -> Option<(u32, f64, f64)> {
    let all: Vec<(DisplayInfo, (u32, u32))> = displays().await.unwrap_or_default().into_iter().map(|d| {
        let size = shot_size(&d);
        (d, size)
    }).collect();
    move |x, y| {
        let (d, (w, h)) = all.iter().find(|(d, _)| x >= d.x && y >= d.y && x < d.x + d.points_width && y < d.y + d.points_height)?;
        let (nx, ny) = ((x - d.x) / d.points_width.max(1.0), (y - d.y) / d.points_height.max(1.0));
        Some((d.id, nx * *w as f64, ny * *h as f64))
    }
}

pub(crate) fn announce(kind: &str, detail: String, at: Option<(u32, f32, f32)>) {
    let agent = match crate::grants::current() {
        crate::grants::Actor::Agent(g) => Some(g.client_name),
        crate::grants::Actor::Owner => None,
    };
    info!("agent{}: {kind} {detail}", agent.as_deref().map(|a| format!(" ({a})")).unwrap_or_default());
    broadcast(ServerMsg::AgentAction {
        agent,
        kind: kind.into(),
        detail,
        display: at.map(|a| a.0),
        x: at.map(|a| a.1),
        y: at.map(|a| a.2),
    });
}

/// Where the pointer was last put (global points), for checking what a click there reaches.
static POINTER: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// Stopped while a step of a longer action was coming: the rest of it doesn't happen.
pub(crate) fn still_allowed() -> Result<(), Refused> {
    if with(|s| s.status.stopped) {
        return Err(Refused("The user stopped the agent. Don't continue; tell them what you were doing.".into()));
    }
    Ok(())
}

fn inject(events: impl IntoIterator<Item = InputEvent>) -> Result<(), Refused> {
    use crate::grants::{Target, check_input};
    let events: Vec<InputEvent> = events.into_iter().collect();
    // Letting go is never refused: a button or key left down would stay down.
    if events.iter().any(|e| !matches!(e, InputEvent::MouseUp { .. } | InputEvent::KeyUp { .. })) {
        still_allowed()?;
    }
    if events.iter().any(|e| matches!(e, InputEvent::KeyDown { .. })) {
        check_input(Target::Keys).map_err(Refused)?;
    }
    if events.iter().any(|e| matches!(e, InputEvent::MouseDown { .. } | InputEvent::Scroll { .. })) {
        // Checked again at the press: what's under the pointer may have changed.
        let (x, y) = POINTER.lock().unwrap().unwrap_or((0.0, 0.0));
        check_input(Target::Point(x, y)).map_err(Refused)?;
    }
    if events.iter().any(|e| matches!(e, InputEvent::MouseMove { .. } | InputEvent::MouseMoveBy { .. })) {
        crate::cursor::moved_by(crate::cursor::AGENT);
    }
    let shared = shared()?;
    let mut sink = shared.injector.lock().unwrap();
    for ev in events {
        sink.handle(ev);
    }
    Ok(())
}

fn move_to(d: &DisplayInfo, x: f32, y: f32) -> Result<(), Refused> {
    still_allowed()?;
    let at = (d.x + x as f64 * d.points_width, d.y + y as f64 * d.points_height);
    crate::grants::check_input(crate::grants::Target::Point(at.0, at.1)).map_err(Refused)?;
    *POINTER.lock().unwrap() = Some(at);
    crate::cursor::moved_by(crate::cursor::AGENT);
    shared()?.injector.lock().unwrap().move_on_display(d.id, x, y);
    Ok(())
}

/// An agent under a grant doesn't see protected apps (passwords, keychains…), or apps
/// outside its limit, when they're in front.
pub(crate) fn screen_visible() -> Result<(), Refused> {
    let crate::grants::Actor::Agent(g) = crate::grants::current() else { return Ok(()) };
    let Some(front) = crate::grants::frontmost_app() else { return Ok(()) };
    if crate::grants::PROTECTED_APPS.contains(&front.as_str()) {
        return Err(Refused(format!("{front} is in front, and agents don't see it. Ask the person to switch away with request_help.")));
    }
    if let Some(apps) = &g.apps
        && !apps.contains(&front)
    {
        return Err(Refused(format!("This agent only sees {}; {front} is in front.", apps.join(", "))));
    }
    Ok(())
}

/// A snapshot's marks ([n, x, y, w, h], global points) whose element is what's on top at
/// its middle: not behind another window. At most 99.
async fn visible_marks(snap: &Value) -> Vec<[f64; 5]> {
    let bundle = snap["bundle"].as_str().map(str::to_string);
    let marks: Vec<[f64; 5]> = snap["marks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let a = m.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?, a.get(3)?.as_f64()?, a.get(4)?.as_f64()?])
        })
        .collect();
    tokio::task::spawn_blocking(move || {
        marks
            .into_iter()
            .filter(|m| m[3] > 0.0 && m[4] > 0.0)
            .filter(|m| bundle.is_some() && crate::grants::target_app(crate::grants::Target::Point(m[1] + m[3] / 2.0, m[2] + m[4] / 2.0)) == bundle)
            .take(99)
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// `marks`: a snapshot whose elements to number on the picture.
pub async fn screenshot(id: Option<u32>, max: Option<[u32; 2]>, marks: Option<&Value>) -> Result<Value, Refused> {
    may_act(true).await?;
    screen_visible()?;
    let d = display(id).await?;
    let max = max.unwrap_or(DEFAULT_MAX).map(|v| v.clamp(16, LARGEST));
    let id = d.id;
    // Changes from here on are after this picture (a wait can count them with `since`).
    follow(id).await?;
    let seq = crate::damage::seq();
    let shared = shared()?;
    // A source may need a moment for its first picture (Linux keeps them only on demand).
    let frame = tokio::task::spawn_blocking(move || {
        let start = Instant::now();
        loop {
            if let Some(f) = shared.video.picture(id, max) {
                return Some(f);
            }
            if start.elapsed() > Duration::from_secs(2) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    })
    .await
    .map_err(|e| Refused(e.to_string()))?
    .ok_or_else(|| Refused("couldn't take a screenshot of that display".into()))?;
    let mut frame = frame;
    for m in marks.and_then(|s| s["marks"].as_array()).into_iter().flatten() {
        let Some([n, x, y, w, h]) = m.as_array().and_then(|a| <[Value; 5]>::try_from(a.clone()).ok()) else { continue };
        let (Some(n), Some(x), Some(y), Some(w), Some(h)) = (n.as_u64(), x.as_f64(), y.as_f64(), w.as_f64(), h.as_f64()) else { continue };
        // Global points to this picture's pixels.
        let (sx, sy) = (frame.width as f64 / d.points_width.max(1.0), frame.height as f64 / d.points_height.max(1.0));
        crate::marks::draw(&mut frame, n as usize, [(x - d.x) * sx, (y - d.y) * sy, w * sx, h * sy]);
    }
    let png = crate::lossless::encode_png(&frame, [0, 0, frame.width, frame.height])
        .map_err(|e| Refused(format!("{e:#}")))?;
    with(|s| s.sizes.insert((asker(), id), (frame.width as u32, frame.height as u32)));
    announce("screenshot", format!("of display {id}"), None);
    Ok(json!({
        "display": id,
        "width": frame.width,
        "height": frame.height,
        "seq": seq,
        "png": base64::engine::general_purpose::STANDARD.encode(png),
    }))
}

/// Follows display `id`'s changes for a while (an agent is looking at it).
async fn follow(id: u32) -> Result<(), Refused> {
    let shared = shared()?;
    tokio::task::spawn_blocking(move || crate::damage::follow(&shared.video, id)).await.map_err(|e| Refused(e.to_string()))
}

/// Runs its closure when dropped.
struct OnDrop<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f();
        }
    }
}

fn button_code(name: Option<&str>) -> Result<u8, Refused> {
    Ok(match name.unwrap_or("left") {
        "left" => 0,
        "middle" => 1,
        "right" => 2,
        other => return Err(Refused(format!("unknown button {other:?}"))),
    })
}

pub async fn click(id: Option<u32>, x: f64, y: f64, button: Option<&str>, count: u8) -> Result<Value, Refused> {
    may_act(false).await?;
    let d = display(id).await?;
    let b = button_code(button)?;
    let (nx, ny) = normalize(&d, x, y);
    move_to(&d, nx, ny)?;
    for _ in 0..count.clamp(1, 3) {
        inject([InputEvent::MouseDown { button: b }, InputEvent::MouseUp { button: b }])?;
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let what = match (count, button.unwrap_or("left")) {
        (2, _) => "double-click",
        (3, _) => "triple-click",
        (_, "right") => "right-click",
        _ => "click",
    };
    announce(what, format!("at {x:.0}, {y:.0}"), Some((d.id, nx, ny)));
    Ok(json!({ "ok": true }))
}

pub async fn pointer(id: Option<u32>, x: f64, y: f64) -> Result<Value, Refused> {
    may_act(false).await?;
    let d = display(id).await?;
    let (nx, ny) = normalize(&d, x, y);
    move_to(&d, nx, ny)?;
    announce("move", format!("to {x:.0}, {y:.0}"), Some((d.id, nx, ny)));
    Ok(json!({ "ok": true }))
}

pub async fn drag(id: Option<u32>, from: [f64; 2], to: [f64; 2]) -> Result<Value, Refused> {
    may_act(false).await?;
    let d = display(id).await?;
    let (fx, fy) = normalize(&d, from[0], from[1]);
    let (tx, ty) = normalize(&d, to[0], to[1]);
    move_to(&d, fx, fy)?;
    inject([InputEvent::MouseDown { button: 0 }])?;
    {
        // However the drag ends (refused halfway, stopped, its request gone), the button comes up.
        let _release = OnDrop(Some(|| {
            let _ = inject([InputEvent::MouseUp { button: 0 }]);
        }));
        // In steps, so apps see a drag rather than a jump.
        const STEPS: u32 = 12;
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            tokio::time::sleep(Duration::from_millis(16)).await;
            move_to(&d, fx + (tx - fx) * t, fy + (ty - fy) * t)?;
        }
    }
    announce("drag", format!("from {:.0}, {:.0} to {:.0}, {:.0}", from[0], from[1], to[0], to[1]), Some((d.id, tx, ty)));
    Ok(json!({ "ok": true }))
}

pub async fn scroll(id: Option<u32>, x: f64, y: f64, dx: f64, dy: f64) -> Result<Value, Refused> {
    may_act(false).await?;
    let d = display(id).await?;
    let (nx, ny) = normalize(&d, x, y);
    move_to(&d, nx, ny)?;
    inject([InputEvent::Scroll { dx: dx as f32, dy: dy as f32 }])?;
    announce("scroll", format!("by {dx:.0}, {dy:.0}"), Some((d.id, nx, ny)));
    Ok(json!({ "ok": true }))
}

pub async fn type_text(text: &str) -> Result<Value, Refused> {
    may_act(false).await?;
    if text.chars().count() > 10_000 {
        return Err(Refused("too much text at once (10,000 characters at most)".into()));
    }
    crate::grants::check_input(crate::grants::Target::Keys).map_err(Refused)?;
    let typed = shared()?.injector.lock().unwrap().type_text(text);
    if !typed {
        // Key by key on a US layout.
        let mut events = Vec::new();
        for c in text.chars() {
            events.extend(
                crate::keys::char_events(c)
                    .ok_or_else(|| Refused(format!("can't type {c:?} on this computer; try pasting it")))?,
            );
        }
        inject(events)?;
    }
    // An agent's typing isn't shown to viewers or logged, nor anyone's into a password
    // field: it may be a secret.
    let shown = if matches!(crate::grants::current(), crate::grants::Actor::Agent(_)) || crate::grants::secure_input() {
        format!("{} characters", text.chars().count())
    } else {
        let shown: String = text.chars().take(60).collect();
        let more = if text.chars().count() > 60 { "…" } else { "" };
        format!("{shown:?}{more}")
    };
    announce("type", shown, None);
    Ok(json!({ "ok": true }))
}

pub async fn key(keys: &str) -> Result<Value, Refused> {
    may_act(false).await?;
    crate::grants::check_input(crate::grants::Target::Keys).map_err(Refused)?;
    let codes = crate::keys::combo(keys).map_err(Refused)?;
    let mut events: Vec<InputEvent> = codes.iter().map(|&keycode| InputEvent::KeyDown { keycode }).collect();
    events.extend(codes.iter().rev().map(|&keycode| InputEvent::KeyUp { keycode }));
    inject(events)?;
    announce("key", shown_keys(keys), None);
    Ok(json!({ "ok": true }))
}

/// Keys as viewers and the log see them: not which ones, while a password field has the
/// keyboard (a password typed key by key would be spelled out).
fn shown_keys(keys: &str) -> String {
    if crate::grants::secure_input() { "a key, into a password field".into() } else { keys.to_string() }
}

/// What `wait_for_change` waits for (crate::damage::Wait, as an agent gives it).
pub struct WaitFor {
    /// For a change first (after `since`, or the call).
    pub change: bool,
    /// Then for quiet this long; by default 300 ms, or none after a change.
    pub idle: Option<Duration>,
    /// x, y, width, height in the pixels of the latest screenshot of the display.
    pub region: Option<[f64; 4]>,
    /// A `seq` from a screenshot, an action or an earlier wait.
    pub since: Option<u64>,
    pub timeout: Duration,
}

/// Waits for the display (or part of it) to settle, or to change (or for `timeout`), from
/// what capture says changed: nothing is missed for being small.
pub async fn wait_for_change(id: Option<u32>, w: WaitFor) -> Result<Value, Refused> {
    may_act(true).await?;
    let d = display(id).await?;
    let region = match w.region {
        None => None,
        Some(r) => Some(region_of(&d, r)?),
    };
    follow(d.id).await?;
    let idle = w.idle.unwrap_or(if w.change { Duration::ZERO } else { crate::damage::DEFAULT_IDLE });
    let waited = crate::damage::wait(d.id, crate::damage::Wait { change: w.change, idle, region, since: w.since, timeout: w.timeout }).await;
    Ok(json!({
        "changed": waited.changed,
        "timed_out": waited.timed_out,
        "seq": waited.seq,
        "waited_ms": waited.waited.as_millis() as u64,
    }))
}

/// `[x, y, width, height]` in the pixels of the latest screenshot of `d`, as 0..1 of it.
fn region_of(d: &DisplayInfo, [x, y, w, h]: [f64; 4]) -> Result<crate::damage::Region, Refused> {
    let (sw, sh) = shot_size(d);
    let (sw, sh) = (sw.max(1) as f64, sh.max(1) as f64);
    if !(w > 0.0 && h > 0.0) || [x, y, w, h].iter().any(|v| !v.is_finite()) {
        return Err(Refused("region needs a width and a height".into()));
    }
    if x >= sw || y >= sh || x + w <= 0.0 || y + h <= 0.0 {
        return Err(Refused(format!("region is off the screenshot ({sw}×{sh} pixels)")));
    }
    Ok(crate::damage::Region { x: x / sw, y: y / sh, w: w / sw, h: h / sh })
}

/// Asks the person something and waits for their answer: `help` (they do something, then
/// say done) or `confirm` (yes or no).
/// A question an agent asked, until the agent has its answer: who asked (only they may
/// collect it), and the answer once there is one (`None` inside: nobody answered in time).
struct Waiting {
    kind: &'static str,
    asker: String,
    text: String,
    answer: Option<Option<Answer>>,
    /// Kept this long after the answer comes, for the agent to collect.
    until: Instant,
    /// Calls waiting for the answer right now (an agent's retry and its first try): each gets
    /// it, and the last one to collect it takes it away.
    waiters: usize,
}

static WAITING: Mutex<Option<HashMap<u64, Waiting>>> = Mutex::new(None);

fn waiting<R>(f: impl FnOnce(&mut HashMap<u64, Waiting>) -> R) -> R {
    let mut w = WAITING.lock().unwrap();
    let map = w.get_or_insert_with(HashMap::new);
    map.retain(|_, x| x.until > Instant::now());
    f(map)
}

/// Who's asking: an agent's grant, or the owner's own tools.
pub(crate) fn asker() -> String {
    match crate::grants::current() {
        crate::grants::Actor::Agent(g) => g.id,
        crate::grants::Actor::Owner => "owner".into(),
    }
}

/// Asks the person and waits for their answer: `help` (they do something, then say done)
/// or `confirm` (yes or no). With `wait` (agents in the cloud, whose requests can't stay
/// open for long), gives up waiting after it and says the question is pending; the
/// question stays up, and `check_answer` collects the answer later.
pub async fn ask(kind: &'static str, text: &str, wait: Option<Duration>) -> Result<Value, Refused> {
    // Asking touches nothing: it doesn't wait for the person to stop using the computer.
    may_act(true).await?;
    let mut text: String = text.chars().take(500).collect();
    if let crate::grants::Actor::Agent(g) = crate::grants::current() {
        text = format!("{} ({}): {text}", g.client_name, g.domain);
    }
    let who = asker();
    // The same question again (an agent retrying): the one already up, not another.
    let (same, open) = waiting(|w| {
        let mine = w.iter().filter(|(_, x)| x.asker == who && x.answer.is_none());
        let same = mine.clone().find(|(_, x)| x.kind == kind && x.text == text).map(|(id, _)| *id);
        (same, mine.count())
    });
    if let Some(id) = same {
        return wait_answer(id, wait.unwrap_or(ASK_WAIT + Duration::from_secs(1))).await;
    }
    if open >= MAX_OPEN_ASKS {
        return Err(Refused(format!("{open} of your questions are still waiting for the person; collect their answers with check_answer first.")));
    }
    let (id, rx) = post_ask(kind, &text, None);
    waiting(|w| w.insert(id, Waiting { kind, asker: who, text: text.clone(), answer: None, until: Instant::now() + ASK_WAIT + KEEP_ANSWER, waiters: 0 }));
    tokio::spawn(async move {
        let answer = collect(id, rx, ASK_WAIT).await;
        waiting(|w| {
            if let Some(x) = w.get_mut(&id) {
                x.answer = Some(answer);
                x.until = Instant::now() + KEEP_ANSWER;
            }
        });
    });
    wait_answer(id, wait.unwrap_or(ASK_WAIT + Duration::from_secs(1))).await
}

/// Questions one agent may have waiting at once.
const MAX_OPEN_ASKS: usize = 3;

/// How long an answer waits for the agent to collect it.
const KEEP_ANSWER: Duration = Duration::from_secs(3600);

/// The answer to an earlier question (`check_answer`), waiting up to `wait` for it.
pub async fn check_answer(id: u64, wait: Duration) -> Result<Value, Refused> {
    let mine = waiting(|w| w.get(&id).map(|x| x.asker == asker()));
    match mine {
        Some(true) => wait_answer(id, wait).await,
        _ => Err(Refused(format!("No question {id} of yours is waiting; ask again if you still need to."))),
    }
}

async fn wait_answer(id: u64, wait: Duration) -> Result<Value, Refused> {
    let start = Instant::now();
    waiting(|w| w.get_mut(&id).map(|x| x.waiters += 1));
    // Gone (its request ended) or done, this call isn't waiting any more.
    let mut leave = OnDrop(Some(move || {
        waiting(|w| w.get_mut(&id).map(|x| x.waiters = x.waiters.saturating_sub(1)));
    }));
    loop {
        let state = waiting(|w| w.get(&id).map(|x| (x.kind, x.answer.clone())));
        match state {
            Some((kind, Some(answer))) => {
                // Left and, if last, took it away: one step, so nobody finds it gone early.
                leave.0 = None;
                waiting(|w| {
                    if let Some(x) = w.get_mut(&id) {
                        x.waiters = x.waiters.saturating_sub(1);
                        if x.waiters == 0 {
                            w.remove(&id);
                        }
                    }
                });
                let answer = answer.ok_or_else(|| Refused("Nobody answered.".into()))?;
                return Ok(match kind {
                    "confirm" => json!({ "kind": kind, "approved": answer.ok, "note": answer.note }),
                    _ => json!({ "kind": kind, "done": answer.ok, "note": answer.note }),
                });
            }
            Some((kind, None)) if start.elapsed() >= wait => {
                return Ok(json!({ "kind": kind, "pending": true, "id": id }));
            }
            Some(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            None => return Err(Refused(format!("No question {id} is waiting."))),
        }
    }
}

/// Asks the owner (in viewers, the Glass app and a notification) and waits for the answer;
/// `None` if nobody answers in time. `consent` asks show `choices` to pick from.
pub async fn ask_owner(kind: &'static str, text: &str, choices: Option<Vec<String>>, wait: Duration) -> Option<Answer> {
    let (id, rx) = post_ask(kind, text, choices);
    collect(id, rx, wait).await
}

/// The answer, or `None` (and the question taken down) after `wait`.
pub(crate) async fn collect(id: u64, rx: oneshot::Receiver<Answer>, wait: Duration) -> Option<Answer> {
    match tokio::time::timeout(wait, rx).await {
        Ok(Ok(a)) => Some(a),
        _ => {
            with(|s| s.asks.remove(&id));
            broadcast(ServerMsg::AgentAnswered { id });
            None
        }
    }
}

/// Puts a question up for the owner: viewers, the Glass app, a notification.
pub(crate) fn post_ask(kind: &'static str, text: &str, choices: Option<Vec<String>>) -> (u64, oneshot::Receiver<Answer>) {
    let (tx, rx) = oneshot::channel();
    let id = with(|s| {
        let id = new_ask_id();
        s.asks.insert(id, Ask { kind, text: text.to_string(), choices: choices.clone(), reply: tx });
        id
    });
    // What an agent is about to type may be in it: not for the log.
    info!("agent: asks ({kind}), {} characters", text.chars().count());
    crate::testmode::record("agent", json!({ "ask": kind, "text": text, "choices": choices }));
    broadcast(ServerMsg::AgentAsk { id, kind, text: text.to_string(), choices });
    let title = match kind {
        "help" => "An agent needs your help",
        "consent" => "An agent asks to use this computer",
        _ => "An agent asks before it acts",
    };
    if kind == "consent" {
        // The request id isn't for people; where to answer is.
        let shown = text.rsplit_once(" [").map_or(text, |(t, _)| t);
        crate::notify::notify(title, &format!("{shown} Answer in Glass › AI agents, or in a viewer."));
    } else {
        crate::notify::notify(title, text);
    }
    crate::push::agent_ask(id, kind, text);
    (id, rx)
}

/// Withdraws a question nobody needs answered any more.
pub fn withdraw(id_text: &str) {
    let ids: Vec<u64> = with(|s| s.asks.iter().filter(|(_, a)| a.text == id_text).map(|(id, _)| *id).collect());
    for id in ids {
        with(|s| s.asks.remove(&id));
        broadcast(ServerMsg::AgentAnswered { id });
    }
}

/// One action by an agent under a grant: allowed by its scopes and budget, run with the
/// grant in force (so input is checked against its apps), and written to the audit log.
pub async fn act_as(grant: &crate::grants::Grant, action: Action, charge: bool) -> Result<Value, Refused> {
    let (name, view_only) = action.describe();
    let needed = if view_only { crate::grants::VIEW } else { crate::grants::USE };
    if !grant.has(needed) {
        crate::grants::audit(grant, name, "refused: not allowed by its grant", None, false);
        return Err(Refused(format!("This agent isn't allowed to {name} (it needs {needed}).")));
    }
    match if charge { crate::grants::spend(grant) } else { crate::grants::Spend::Ok } {
        crate::grants::Spend::Ok => {}
        over => {
            if matches!(over, crate::grants::Spend::JustOver) {
                crate::grants::audit(grant, name, "refused: hourly limit reached", None, false);
                crate::push::activity(
                    &format!("{} reached its hourly limit", grant.client_name),
                    &format!("It's held until the hour ends. Resume agents in Glass to let it continue now ({} actions an hour).", crate::grants::HOURLY_BUDGET),
                    "agent-budget",
                );
            }
            return Err(Refused(format!(
                "This agent used its {} actions for this hour. It can continue next hour, or when the owner resumes agents in Glass.",
                crate::grants::HOURLY_BUDGET
            )));
        }
    }
    AGENT_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
    let touches = action.touches();
    if touches {
        crate::gate::acted();
    }
    let detail = action.audit_detail();
    // The app in front when it acted (after, a click may have switched apps).
    let app = crate::grants::frontmost_app();
    let actor = crate::grants::Actor::Agent(grant.clone());
    let result = crate::grants::ACTOR.scope(actor, act(action)).await;
    if touches {
        crate::gate::acted();
    }
    AGENT_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
    match &result {
        Ok(_) => crate::grants::audit(grant, name, &detail, app.as_deref(), true),
        Err(Refused(why)) => crate::grants::audit(grant, name, &format!("{detail} — refused: {why}"), app.as_deref(), false),
    }
    result
}

// ---- HTTP ----

pub fn routes() -> axum::Router {
    let _ = STARTED.compare_exchange(0, epoch_ms() / 1000, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
    axum::Router::new()
        .route("/agent/v1/displays", get(http_displays))
        .route("/agent/v1/status", get(http_status))
        .route("/agent/v1/act", post(http_act))
        .route("/agent/v1/review", post(http_review))
}

type Peer = ConnectInfo<SocketAddr>;

fn reply(result: Result<Value, Refused>) -> Response<Body> {
    match result {
        Ok(v) => Json(v).into_response(),
        Err(Refused(msg)) => (StatusCode::CONFLICT, Json(json!({ "error": msg }))).into_response(),
    }
}

async fn owner(peer: &Peer, headers: &HeaderMap) -> Option<Response<Body>> {
    (!crate::forward::is_owner(peer.0.ip(), headers).await)
        .then(|| (StatusCode::FORBIDDEN, Json(json!({ "error": "owner only" }))).into_response())
}

/// The displays, for an agent under a grant: scoped, counted and logged like any action.
pub async fn displays_as(grant: &crate::grants::Grant) -> Result<Value, Refused> {
    if !grant.has(crate::grants::VIEW) {
        return Err(Refused("This agent isn't allowed to see the screen.".into()));
    }
    if !matches!(crate::grants::spend(grant), crate::grants::Spend::Ok) {
        return Err(Refused(format!("This agent used its {} actions for this hour.", crate::grants::HOURLY_BUDGET)));
    }
    let v = displays_json().await;
    crate::grants::audit(grant, "list_displays", "", None, v.is_ok());
    v
}

/// The displays, as agents see them.
pub async fn displays_json() -> Result<Value, Refused> {
    Ok(json!(displays().await?.iter().map(|d| json!({
        "id": d.id, "width": d.width, "height": d.height, "main": d.main,
        "x": d.x, "y": d.y,
    })).collect::<Vec<_>>()))
}

async fn http_displays(peer: Peer, headers: HeaderMap) -> Response<Body> {
    if let Some(r) = owner(&peer, &headers).await {
        return r;
    }
    reply(displays_json().await.map(|all| json!({ "displays": all })))
}

async fn http_status(peer: Peer, headers: HeaderMap) -> Response<Body> {
    if let Some(r) = owner(&peer, &headers).await {
        return r;
    }
    Json(json!({ "status": with(|s| s.status) })).into_response()
}

/// One action: `{"action": "click", "x": …, "y": …, "display": …}` and so on.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Screenshot { display: Option<u32>, max_width: Option<u32>, max_height: Option<u32>, #[serde(default)] marks: bool },
    Click { display: Option<u32>, x: f64, y: f64, button: Option<String>, #[serde(default)] count: Option<u8> },
    Move { display: Option<u32>, x: f64, y: f64 },
    Drag { display: Option<u32>, from_x: f64, from_y: f64, to_x: f64, to_y: f64 },
    Scroll { display: Option<u32>, x: f64, y: f64, #[serde(default)] dx: f64, #[serde(default)] dy: f64 },
    Type { text: String },
    Key { keys: String },
    WaitForChange {
        display: Option<u32>,
        timeout_ms: Option<u64>,
        idle_ms: Option<u64>,
        #[serde(default)]
        change: bool,
        /// x, y, width, height in screenshot pixels.
        region: Option<[f64; 4]>,
        since: Option<u64>,
    },
    Snapshot { app: Option<String>, #[serde(default)] all_windows: bool, max_lines: Option<usize>, #[serde(default)] find: Option<String> },
    Press { #[serde(rename = "ref")] target: String },
    SetValue { #[serde(rename = "ref")] target: String, text: String },
    RequestHelp { text: String, wait_ms: Option<u64> },
    Confirm { text: String, wait_ms: Option<u64> },
    CheckAnswer { id: u64, wait_ms: Option<u64> },
    /// Records the screen for `seconds`, or starts a recording (`start`) or stops one
    /// (`stop`, its id).
    Record { seconds: Option<f64>, #[serde(default)] start: bool, stop: Option<u64> },
    /// One command in the owner's shell (`shell`): off unless the owner turned it on.
    RunCommand { command: String, cwd: Option<String>, timeout_ms: Option<u64>, stdin: Option<String> },
    /// Opens an app (name or bundle id) or a web page.
    Open { app: Option<String>, url: Option<String> },
    /// The apps running here, with their windows and which is in front.
    Apps,
    /// A link that opens one app alone on a phone or tablet (`glass link --app`). Owner only.
    AppLink {
        app: String,
        /// How long the device keeps access once it opens the link (minutes; a day if not said).
        minutes: Option<u64>,
        #[serde(default)]
        view_only: bool,
        /// Works from any network (through glassdesk.dev), not just the tailnet.
        #[serde(default)]
        anywhere: bool,
    },
}

impl Action {
    /// Whether it may click or type (asking the person something doesn't).
    fn touches(&self) -> bool {
        !self.describe().1 && !matches!(self, Action::RequestHelp { .. } | Action::Confirm { .. } | Action::CheckAnswer { .. })
    }

    /// Its name, and whether it only looks.
    pub fn describe(&self) -> (&'static str, bool) {
        match self {
            Action::Screenshot { .. } => ("screenshot", true),
            Action::WaitForChange { .. } => ("wait_for_change", true),
            Action::Snapshot { .. } => ("snapshot", true),
            Action::Press { .. } => ("press", false),
            Action::SetValue { .. } => ("set_value", false),
            Action::Click { .. } => ("click", false),
            Action::Move { .. } => ("move", false),
            Action::Drag { .. } => ("drag", false),
            Action::Scroll { .. } => ("scroll", false),
            Action::Type { .. } => ("type", false),
            Action::Key { .. } => ("key", false),
            Action::RequestHelp { .. } => ("request_help", false),
            Action::Confirm { .. } => ("confirm", false),
            Action::CheckAnswer { .. } => ("check_answer", false),
            Action::Record { .. } => ("record", true),
            Action::RunCommand { .. } => ("run_command", false),
            Action::Open { .. } => ("open", false),
            Action::Apps => ("apps", true),
            Action::AppLink { .. } => ("app_link", false),
        }
    }

    /// What the audit log keeps (never the text typed).
    fn audit_detail(&self) -> String {
        match self {
            Action::Screenshot { display, .. } | Action::WaitForChange { display, .. } => {
                display.map(|d| format!("display {d}")).unwrap_or_default()
            }
            Action::Click { x, y, button, count, .. } => {
                format!("{} ×{} at {x:.0}, {y:.0}", button.as_deref().unwrap_or("left"), count.unwrap_or(1))
            }
            Action::Move { x, y, .. } | Action::Scroll { x, y, .. } => format!("at {x:.0}, {y:.0}"),
            Action::Drag { from_x, from_y, to_x, to_y, .. } => format!("{from_x:.0}, {from_y:.0} → {to_x:.0}, {to_y:.0}"),
            Action::Type { text } => format!("{} characters", text.chars().count()),
            Action::RunCommand { command, .. } => format!("{} characters", command.chars().count()),
            Action::Open { app, url } => app.clone().or_else(|| url.clone()).unwrap_or_default(),
            Action::Apps => String::new(),
            Action::AppLink { app, .. } => app.clone(),
            Action::Snapshot { app, .. } => app.clone().unwrap_or_default(),
            Action::Press { target } => target.clone(),
            Action::SetValue { target, text } => format!("{target}: {} characters", text.chars().count()),
            Action::Key { keys } => shown_keys(keys),
            Action::RequestHelp { text, .. } | Action::Confirm { text, .. } => text.chars().take(200).collect(),
            Action::CheckAnswer { id, .. } => format!("question {id}"),
            Action::Record { seconds, start, stop } => match (stop, start) {
                (Some(id), _) => format!("stop {id}"),
                (None, true) => "start".into(),
                (None, false) => format!("{} s", seconds.unwrap_or(5.0)),
            },
        }
    }
}

pub async fn act(action: Action) -> Result<Value, Refused> {
    // What the screen shows from here on is this action's doing: a wait after it can count
    // changes since its `seq`.
    let input = !action.describe().1 && !matches!(action, Action::RequestHelp { .. } | Action::Confirm { .. } | Action::CheckAnswer { .. });
    let seq = crate::damage::seq();
    // Where the keyboard is after it: enough, often, to go on without a screenshot.
    let tell = matches!(action, Action::Click { .. } | Action::Drag { .. } | Action::Type { .. } | Action::Key { .. } | Action::Screenshot { .. } | Action::Open { .. } | Action::Press { .. } | Action::SetValue { .. });
    let settle = matches!(action, Action::Click { .. } | Action::Key { .. } | Action::Press { .. });
    let opening = matches!(action, Action::Open { .. });
    let mut v = run(action).await?;
    if input && let Some(o) = v.as_object_mut() {
        o.insert("seq".into(), json!(seq));
    }
    if tell {
        if settle {
            // Focus moves a moment after the click or key.
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        if opening {
            // An app takes a moment to come to the front.
            come_to_front(v["bundle"].as_str()).await;
        }
        if let (Some(now), Some(o)) = (crate::elements::now().await, v.as_object_mut()) {
            o.insert("now".into(), json!(now));
        }
    }
    Ok(v)
}

/// Waits until app `bundle` has the keyboard, so that keys that follow reach it. Where which
/// app that should be isn't known, a moment.
async fn come_to_front(bundle: Option<&str>) {
    let Some(bundle) = bundle else { return tokio::time::sleep(Duration::from_millis(700)).await };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let front = tokio::task::spawn_blocking(|| crate::grants::target_app(crate::grants::Target::Keys)).await.ok().flatten();
        if front.as_deref() == Some(bundle) {
            // In front, it still finishes starting: its menus take shortcuts a moment later.
            return tokio::time::sleep(Duration::from_millis(150)).await;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

async fn run(action: Action) -> Result<Value, Refused> {
    match action {
        Action::Screenshot { display, max_width, max_height, marks } => {
            let max = (max_width.is_some() || max_height.is_some())
                .then(|| [max_width.unwrap_or(LARGEST), max_height.unwrap_or(LARGEST)]);
            if !marks {
                return screenshot(display, max, None).await;
            }
            // The app in front, read first: its elements, numbered on the picture.
            let mut snap = crate::elements::snapshot(None, false, None, None).await;
            let mut display = display;
            if let Ok(snap) = &mut snap {
                let shown = visible_marks(snap).await;
                // On the display most of them are on, unless one was named.
                if display.is_none() {
                    let locate = locator().await;
                    let mut count = std::collections::HashMap::new();
                    for m in &shown {
                        if let Some((d, ..)) = locate(m[1] + m[3] / 2.0, m[2] + m[4] / 2.0) {
                            *count.entry(d).or_insert(0) += 1;
                        }
                    }
                    display = count.into_iter().max_by_key(|(_, n)| *n).map(|(d, _)| d);
                }
                snap["marks"] = json!(shown.iter().map(|m| json!([m[0] as u64, m[1], m[2], m[3], m[4]])).collect::<Vec<_>>());
            }
            let mut v = screenshot(display, max, snap.as_ref().ok()).await?;
            if let Some(o) = v.as_object_mut() {
                o.insert("snapshot_text".into(), match snap {
                    Ok(s) => s["text"].clone(),
                    Err(e) => json!(format!("(No numbered boxes: {})", e.0)),
                });
            }
            Ok(v)
        }
        Action::Click { display, x, y, button, count } => {
            click(display, x, y, button.as_deref(), count.unwrap_or(1)).await
        }
        Action::Move { display, x, y } => pointer(display, x, y).await,
        Action::Drag { display, from_x, from_y, to_x, to_y } => drag(display, [from_x, from_y], [to_x, to_y]).await,
        Action::Scroll { display, x, y, dx, dy } => scroll(display, x, y, dx, dy).await,
        Action::Type { text } => type_text(&text).await,
        Action::Key { keys } => key(&keys).await,
        Action::WaitForChange { display, timeout_ms, idle_ms, change, region, since } => {
            let w = WaitFor {
                change,
                idle: idle_ms.map(|ms| Duration::from_millis(ms.min(60_000))),
                region,
                since,
                timeout: Duration::from_millis(timeout_ms.unwrap_or(10_000).min(60_000)),
            };
            wait_for_change(display, w).await
        }
        Action::Snapshot { app, all_windows, max_lines, find } => crate::elements::snapshot(app, all_windows, max_lines, find).await,
        Action::Press { target } => crate::elements::press(&target).await,
        Action::SetValue { target, text } => crate::elements::set_value(&target, &text).await,
        Action::RequestHelp { text, wait_ms } => ask("help", &text, wait_ms.map(Duration::from_millis)).await,
        Action::Confirm { text, wait_ms } => ask("confirm", &text, wait_ms.map(Duration::from_millis)).await,
        Action::CheckAnswer { id, wait_ms } => {
            check_answer(id, Duration::from_millis(wait_ms.unwrap_or(0).min(ASK_WAIT.as_millis() as u64))).await
        }
        Action::Record { seconds, start, stop } => match (stop, start) {
            (Some(id), _) => crate::clips::stop(id).await,
            (None, true) => crate::clips::start().await,
            (None, false) => crate::clips::record(crate::clips::record_len(seconds.unwrap_or(5.0))?).await,
        },
        Action::RunCommand { command, cwd, timeout_ms, stdin } => crate::shell::run(command, cwd, timeout_ms, stdin).await,
        Action::Open { app, url } => crate::launch::open(app, url).await,
        Action::Apps => crate::launch::apps().await,
        Action::AppLink { app, minutes, view_only, anywhere } => crate::launch::app_link(app, minutes, view_only, anywhere).await,
    }
}

/// Whether a call from `glass mcp` may run, asked before it does (`gate`).
async fn http_review(peer: Peer, headers: HeaderMap, body: axum::body::Bytes) -> Response<Body> {
    if let Some(r) = owner(&peer, &headers).await {
        return r;
    }
    if let Some(r) = crate::origin::require_json(&headers) {
        return r;
    }
    reply(crate::gate::review_own(&serde_json::from_slice(&body).unwrap_or_default()).await)
}

async fn http_act(peer: Peer, headers: HeaderMap, body: axum::body::Bytes) -> Response<Body> {
    if let Some(r) = owner(&peer, &headers).await {
        return r;
    }
    // Never a page elsewhere posting text/plain without asking (no preflight).
    if let Some(r) = crate::origin::require_json(&headers) {
        return r;
    }
    let from = serde_json::from_slice::<Value>(&body).map(|v| v["from"].clone()).unwrap_or_default();
    match serde_json::from_slice::<Action>(&body) {
        Ok(action) => {
            // An agent on the owner's own tools can reach this computer's screen too.
            AGENT_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
            let touches = action.touches();
            if touches {
                crate::gate::acted();
            }
            let result = if from["by"] == "person" {
                let result = act(action).await;
                if touches {
                    also_human();
                }
                result
            } else {
                // From an older `glass mcp`, who it is isn't known.
                act_in(serde_json::from_value(from).unwrap_or_default(), action, act).await
            };
            if touches {
                crate::gate::acted();
            }
            AGENT_AT.store(epoch_ms(), std::sync::atomic::Ordering::Relaxed);
            reply(result)
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(w: usize, h: usize) -> DisplayInfo {
        DisplayInfo { id: 99, width: w, height: h, x: 0.0, y: 0.0, points_width: w as f64, points_height: h as f64, main: true, builtin: false }
    }

    /// When a person last used the computer is one value for the whole program. Tests that set it,
    /// or need it left alone, hold this, one at a time, and start with nobody having done anything.
    async fn nobody_there() -> tokio::sync::MutexGuard<'static, ()> {
        static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let one = ONE.lock().await;
        for at in [&HUMAN_AT, &ALSO_HUMAN_AT, &HANDED_AT] {
            at.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        one
    }

    #[test]
    fn stopped_stays_stopped_until_allowed() {
        let stopped = Status { paused: false, stopped: true };
        let paused = Status { paused: true, stopped: false };
        let running = Status::default();
        assert_eq!(next_status(stopped, "pause"), Some((stopped, false)), "never both");
        assert_eq!(next_status(stopped, "resume"), Some((stopped, false)), "no fresh hour while stopped");
        assert_eq!(next_status(stopped, "allow"), Some((running, true)));
        assert_eq!(next_status(running, "pause"), Some((paused, false)));
        assert_eq!(next_status(paused, "stop"), Some((stopped, false)));
        assert_eq!(next_status(paused, "resume"), Some((running, true)));
        assert_eq!(next_status(running, "resume"), Some((running, false)), "nothing to resume: no fresh hour");
        assert_eq!(next_status(running, "allow"), Some((running, false)));
        assert_eq!(next_status(running, "explode"), None);
    }

    #[test]
    fn a_status_that_cant_be_read_counts_as_stopped() {
        let stopped = Status { paused: false, stopped: true };
        let missing = Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert_eq!(parse_status(missing), Status::default());
        assert_eq!(parse_status(Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))), stopped);
        assert_eq!(parse_status(Ok(b"{\"stopp".to_vec())), stopped);
        assert_eq!(parse_status(Ok(b"null".to_vec())), stopped);
        assert_eq!(parse_status(Ok(br#"{"paused":true,"stopped":false}"#.to_vec())), Status { paused: true, stopped: false });
        assert_eq!(parse_status(Ok(br#"{"paused":true,"stopped":true}"#.to_vec())), stopped, "an old file with both");
    }

    #[test]
    fn what_was_held_is_released_however_the_step_ends() {
        let mut released = 0;
        let mut refused = || -> Result<(), &'static str> {
            let _up = OnDrop(Some(|| released += 1));
            Err("refused halfway")
        };
        assert!(refused().is_err());
        assert_eq!(released, 1);
    }

    #[tokio::test]
    async fn a_retry_and_its_first_try_both_get_the_answer_then_it_is_gone() {
        let id = new_ask_id();
        waiting(|w| w.insert(id, Waiting { kind: "confirm", asker: "a".into(), text: "t".into(), answer: None, until: Instant::now() + Duration::from_secs(60), waiters: 0 }));
        let first = tokio::spawn(wait_answer(id, Duration::from_secs(30)));
        let retry = tokio::spawn(wait_answer(id, Duration::from_secs(30)));
        while waiting(|w| w.get(&id).map_or(0, |x| x.waiters)) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        waiting(|w| w.get_mut(&id).map(|x| x.answer = Some(Some(Answer { ok: true, note: None }))));
        assert_eq!(first.await.unwrap().unwrap()["approved"], true);
        assert_eq!(retry.await.unwrap().unwrap()["approved"], true);
        assert!(wait_answer(id, Duration::ZERO).await.is_err(), "collected");
    }

    #[tokio::test]
    async fn an_answer_nobody_was_there_for_stays_for_the_next_call() {
        let id = new_ask_id();
        waiting(|w| w.insert(id, Waiting { kind: "confirm", asker: "a".into(), text: "t".into(), answer: None, until: Instant::now() + Duration::from_secs(60), waiters: 0 }));
        assert_eq!(wait_answer(id, Duration::ZERO).await.unwrap()["pending"], true);
        assert_eq!(waiting(|w| w.get(&id).map(|x| x.waiters)), Some(0));
        waiting(|w| w.get_mut(&id).map(|x| x.answer = Some(Some(Answer { ok: false, note: None }))));
        assert_eq!(wait_answer(id, Duration::ZERO).await.unwrap()["approved"], false);
        assert!(wait_answer(id, Duration::ZERO).await.is_err());
    }

    #[tokio::test]
    async fn a_revoked_agents_action_goes_no_further() {
        // A grant the store has never heard of, as one revoked and dropped would be.
        let actor = crate::grants::Actor::Agent(crate::grants::Grant::for_test(None));
        assert!(crate::grants::ACTOR.scope(actor, may_act(true)).await.is_err());
    }

    #[test]
    fn a_plan_from_before_the_person_used_the_computer_is_off() {
        // Looked at 10; the person used the computer at 5, then at 20.
        assert!(!must_look(Some(10), 5, 0, false));
        assert!(must_look(Some(10), 20, 0, false));
        assert!(!must_look(Some(10), 20, 0, true), "opening something needs no look");
        assert!(must_look(Some(10), 0, 20, true), "after a handover it does");
        assert!(!must_look(Some(30), 20, 20, false), "looked since");
        assert!(!must_look(None, 20, 20, false), "nothing planned yet");
    }

    #[tokio::test]
    async fn looking_brings_an_agent_up_to_date_but_not_from_inside_a_batch() {
        let _alone = nobody_there().await;
        let who = "own:up-to-date-test";
        let step = |starts| as_step(who, starts, false, async { up_to_date() });
        assert!(step(false).await.is_ok(), "its first");
        seen(|s| s.insert(who.into(), 1));
        also_human();
        assert!(step(false).await.is_err());
        assert!(step(false).await.is_err(), "being refused isn't looking");
        let look = |batch| act_in(Part { who: who.into(), batch, ..Part::default() }, Action::Snapshot { app: None, all_windows: false, max_lines: None, find: None }, |_| async { Ok(json!({})) });
        look(true).await.unwrap();
        assert!(step(false).await.is_err());
        tokio::time::sleep(Duration::from_millis(5)).await;
        look(false).await.unwrap();
        assert!(step(false).await.is_ok());
        // An older `glass mcp` doesn't say who it is.
        assert!(act_in(Part::default(), Action::Apps, |_| async { up_to_date().map(|()| json!({})) }).await.is_ok());
    }

    #[tokio::test]
    async fn what_was_planned_before_a_restart_is_off() {
        let _alone = nobody_there().await;
        let who = "own:restart-test";
        let step = |starts| as_step(who, starts, true, async { up_to_date() });
        assert!(step(false).await.is_err(), "it acted here before, and nothing is known of it");
        let part = Part { who: who.into(), before: true, ..Part::default() };
        act_in(part.clone(), Action::Apps, |_| async { Ok(json!({})) }).await.unwrap();
        assert!(step(false).await.is_err(), "that isn't looking at the screen");
        act_in(part, Action::Screenshot { display: None, max_width: None, max_height: None, marks: false }, |_| async { Ok(json!({})) }).await.unwrap();
        assert!(step(false).await.is_ok());
        assert!(as_step("own:restart-test-2", true, true, async { up_to_date() }).await.is_ok(), "opening something needs no look");
    }

    #[tokio::test]
    async fn a_step_its_agent_gave_up_on_stays_undone() {
        let _alone = nobody_there().await;
        let who = "own:gave-up-test";
        let held = |came| STEP.scope(Some(Step { who: who.into(), starts: false, before: false, came: Some(came) }), async { up_to_date() });
        let now = epoch_ms();
        saw(who, now - 30_000);
        assert!(held(now - 25_000).await.is_ok(), "waited while paused, and nothing else happened");
        saw(who, now);
        assert!(held(now - 25_000).await.is_err());
        assert!(held(now - 100).await.is_ok(), "two calls at once");
    }

    #[tokio::test]
    async fn an_agent_that_only_ran_a_command_is_known() {
        let _alone = nobody_there().await;
        let who = "own:command-test";
        let part = Part { who: who.into(), ..Part::default() };
        act_in(part, Action::Key { keys: "a".into() }, |_| async { Ok(json!({})) }).await.unwrap();
        assert!(as_step(who, false, true, async { up_to_date() }).await.is_ok());
    }

    #[test]
    fn a_step_held_up_on_the_way_is_too_late() {
        assert!(!too_late(None, 1_000_000) && !too_late(Some(995_000), 1_000_000));
        assert!(too_late(Some(980_000), 1_000_000));
        assert!(!too_late(Some(1_000_500), 1_000_000), "clocks differ a little");
    }

    #[test]
    fn coordinates_are_in_the_default_screenshot_until_one_is_taken() {
        let d = display(2560, 1600);
        // Default screenshot: 1280×800.
        assert_eq!(normalize(&d, 640.0, 400.0), (0.5, 0.5));
        with(|s| s.sizes.insert(("owner".into(), 99), (100, 50)));
        assert_eq!(normalize(&d, 25.0, 50.0), (0.25, 1.0));
        with(|s| s.sizes.remove(&("owner".into(), 99)));
    }
}
