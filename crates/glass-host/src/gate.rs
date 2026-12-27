//! What stands between an outside agent and a step on the screen: a Claude chat, Claude Code
//! or another agent that uses Glass's tools. Every tool call is looked at before any of it
//! runs, the same way as in Glass's own chats ([`crate::chats::review`]): most just happen,
//! and what can't be undone waits for the person's yes.
//!
//! An agent's request can't stay open for long, so a step that waits stays blocked here. The
//! agent calls it again to go on. A yes is for one step: the same agent, the same call, the
//! same thing on the screen, once, for a few minutes.
//!
//! Only on a Mac, where Glass can read what a step would act on. Elsewhere agents are told to
//! ask by themselves, as before. This is a filter, not a wall: a program on this computer that
//! can run commands can go around it (see intent/judge-outside-claudes/intent.md).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::computer::{Answer, Refused, may_act, may_act_on_a_yes};
use crate::grants::{Actor, Grant};

/// How long a call waits for the person before it says that they haven't answered.
const HOLD: Duration = Duration::from_secs(20);
/// How long a question stays up.
const ASK_WAIT: Duration = Duration::from_secs(1800);
/// How long a yes is good for.
const YES_LASTS: Duration = Duration::from_secs(300);
/// How long a no counts for the same step.
const NO_LASTS: Duration = Duration::from_secs(600);
/// Questions one agent may put to the person within `NO_LASTS`.
const MOST_QUESTIONS: usize = 12;
/// A yes from this computer's own screen this soon after an agent's input may be its click.
const OWN_CLICK_MS: u64 = 3000;
/// How often the screen may be another one before a yes is given up.
const MOST_MISSES: u8 = 3;
/// The most of a step's text, or of one line of the final version, that a question shows.
const SHOWN: usize = 600;
/// The most lines of the final version that a question shows.
const MOST_LINES: usize = 10;

/// Who wants to act.
pub(crate) struct Who {
    /// Its grant's id, or a name for this run of `glass mcp`.
    id: String,
    name: String,
    grant: Option<Grant>,
    /// It looked or acted here before, perhaps before Glass restarted ([`crate::computer::Part`]).
    before: bool,
}

impl Who {
    pub fn grant(g: &Grant) -> Who {
        Who { id: g.id.clone(), name: format!("{} ({})", g.client_name, g.domain), grant: Some(g.clone()), before: crate::computer::before_start(g.created) }
    }

    /// An agent on one of the owner's own devices, through `glass mcp`.
    pub fn own(run: &str, name: &str, before: bool) -> Who {
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = if name.trim().is_empty() { "An agent".into() } else { name };
        Who { id: format!("own:{run}"), name, grant: None, before }
    }

    fn actor(&self) -> Actor {
        self.grant.clone().map_or(Actor::Owner, Actor::Agent)
    }

    fn audit(&self, tool: &str, what: &str, ok: bool) {
        match &self.grant {
            Some(g) => crate::grants::audit(g, tool, what, None, ok),
            None => tracing::info!("gate: {tool}: {what}"),
        }
    }
}

/// What the person saw when they were asked: the step in words, what it's about to send or buy,
/// and what was in front.
#[derive(Clone, Debug, PartialEq)]
struct Sight {
    steps: Vec<String>,
    /// The final version, in full: who it goes to, what it says, how much. `None`: can't be read.
    version: Option<Vec<String>>,
    place: Option<String>,
}

#[derive(Clone, Debug)]
enum State {
    Waiting,
    Yes,
    No(Option<String>),
}

struct Held {
    question: u64,
    who: String,
    call: String,
    sight: Sight,
    state: State,
    /// Times the screen wasn't what it was, with a yes given.
    missed: u8,
    until: Instant,
}

#[derive(Default)]
struct Book {
    held: Vec<Held>,
    /// Who asked, and when.
    asked: Vec<(String, Instant)>,
    /// Other questions an agent mustn't answer by itself ([`ask`]).
    others: Vec<u64>,
}

static BOOK: Mutex<Book> = Mutex::new(Book { held: Vec::new(), asked: Vec::new(), others: Vec::new() });

fn book<R>(f: impl FnOnce(&mut Book) -> R) -> R {
    let mut b = BOOK.lock().unwrap();
    let now = Instant::now();
    b.held.retain(|h| h.until > now);
    b.asked.retain(|(_, at)| at.elapsed() < NO_LASTS);
    f(&mut b)
}

impl Book {
    fn find(&self, who: &str, call: &str) -> Option<&Held> {
        self.held.iter().find(|h| h.who == who && h.call == call)
    }

    fn waiting(&self, who: &str) -> bool {
        self.held.iter().any(|h| h.who == who && matches!(h.state, State::Waiting))
    }

    /// Takes a yes, so that it can't be used twice.
    fn take_yes(&mut self, who: &str, call: &str) -> Option<Held> {
        let i = self.held.iter().position(|h| h.who == who && h.call == call && matches!(h.state, State::Yes))?;
        Some(self.held.remove(i))
    }

    /// Acting changes what a yes was about.
    fn void_yes(&mut self, who: &str) {
        self.held.retain(|h| h.who != who || !matches!(h.state, State::Yes));
    }

    fn answered(&mut self, question: u64, answer: Option<Answer>) {
        let Some(i) = self.held.iter().position(|h| h.question == question) else { return };
        let (state, lasts) = match answer {
            Some(a) if a.ok => (State::Yes, YES_LASTS),
            Some(a) => (State::No(a.note), NO_LASTS),
            // Nobody answered: it may be asked again.
            None => {
                self.held.remove(i);
                return;
            }
        };
        self.held[i].state = state;
        self.held[i].until = Instant::now() + lasts;
    }
}

/// Whether steps are looked at here. In test mode, only when a test brings a pretend screen.
pub(crate) fn on() -> bool {
    if crate::testmode::enabled() { std::env::var_os("GLASS_TEST_SCREEN").is_some() } else { cfg!(target_os = "macos") }
}

/// Tools that touch nothing, or only put something to the person.
fn free(tool: &str) -> bool {
    crate::mcp::looks_only(tool) || matches!(tool, "confirm" | "request_help" | "check_answer")
}

/// When an agent last used the pointer or keyboard, or was let through to (ms since the epoch).
static ACTED_AT: AtomicU64 = AtomicU64::new(0);

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub(crate) fn acted() {
    ACTED_AT.store(epoch_ms(), Ordering::Relaxed);
}

/// Whether a yes to `question`, from this computer's own screen, may be an agent's own click.
pub(crate) fn may_be_its_own(question: u64) -> bool {
    epoch_ms().saturating_sub(ACTED_AT.load(Ordering::Relaxed)) < OWN_CLICK_MS && book(|b| b.others.contains(&question) || b.held.iter().any(|h| h.question == question))
}

/// Asks the owner yes or no about something an agent wants, with the same care that the yes
/// isn't the agent's own click. `None`: nobody answered.
pub(crate) async fn ask(text: &str, wait: Duration) -> Option<Answer> {
    let (id, reply) = book(|b| {
        let (id, reply) = crate::computer::post_ask("confirm", text, None);
        b.others.push(id);
        (id, reply)
    });
    let answer = crate::computer::collect(id, reply, wait).await;
    book(|b| b.others.retain(|q| *q != id));
    answer
}

/// The owner stopped agents: what they had said yes to is off.
pub(crate) fn stopped() {
    book(|b| b.held.retain(|h| !matches!(h.state, State::Yes)));
}

/// Gets the judge ready, now and then: the first step then doesn't wait for it to start.
fn prepare() {
    static AT: Mutex<Option<Instant>> = Mutex::new(None);
    if crate::testmode::enabled() {
        return;
    }
    let mut at = AT.lock().unwrap();
    if at.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
        *at = Some(Instant::now());
        crate::chats::prepare_judge();
    }
}

/// With every object's keys in order: an agent may send the same step in another one, and on
/// a Mac they stay as they were sent.
fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut all: Vec<_> = o.iter().collect();
            all.sort_by_key(|(k, _)| k.as_str());
            Value::Object(all.into_iter().map(|(k, v)| (k.clone(), sorted(v))).collect())
        }
        Value::Array(a) => a.iter().map(sorted).collect(),
        v => v.clone(),
    }
}

/// The call without what doesn't change what it does.
fn call_of(tool: &str, args: &Value) -> (Value, String) {
    let mut args = args.clone();
    if let Some(o) = args.as_object_mut() {
        o.remove("machine");
        o.remove("screenshot_after");
    }
    let call = json!([tool, sorted(&args)]).to_string();
    (args, call)
}

fn cut(text: &str) -> String {
    let all = text.chars().count();
    if all <= SHOWN {
        return text.into();
    }
    format!("{}… ({all} characters in all)", text.chars().take(SHOWN).collect::<String>())
}

/// A step nobody could put in words from the screen, from the call itself.
fn plainly(tool: &str, args: &Value) -> String {
    let s = |k: &str| args[k].as_str().unwrap_or("");
    match tool {
        "run_command" => {
            let place = if s("cwd").is_empty() { String::new() } else { format!(" in {}", s("cwd")) };
            let input = if s("stdin").is_empty() { "" } else { " with input" };
            format!("Run a command{place}{input}: {}", s("command"))
        }
        "app_link" => format!("Make a link that opens {} for whoever has it", s("app")),
        "drag" => format!("Drag from {}, {} to {}, {}", args["from_x"], args["from_y"], args["to_x"], args["to_y"]),
        "click" => format!("Click at {}, {}, where Glass can't tell what there is", args["x"], args["y"]),
        "type_text" if crate::grants::secure_input() => "Type a password".into(),
        // Where it goes isn't known, so it may be a password.
        "type_text" => format!("Type {} characters somewhere Glass can't read", s("text").chars().count()),
        "press_keys" => format!("Press {}", s("keys")),
        "open" => format!("Open {}", if s("app").is_empty() { s("url") } else { s("app") }),
        other => format!("Use {other}"),
    }
}

/// The steps, or the call itself where they say less.
fn said(tool: &str, args: &Value, steps: Vec<String>) -> Vec<String> {
    let known = steps.last().is_some_and(|s| *s != format!("Use {tool}") && s != "Click somewhere");
    if known { steps } else { vec![plainly(tool, args)] }
}

async fn sight(tool: &str, args: &Value, steps: Vec<String>) -> Sight {
    let steps = said(tool, args, steps);
    let version = if matches!(tool, "click" | "press" | "press_keys") { crate::chats::version(&steps.join(" ")).await } else { Some(Vec::new()) };
    Sight { steps, version, place: crate::chats::place().await }
}

const WAITING: &str = "The person hasn't answered yet, so this step hasn't happened. Do nothing else on the computer: call the same tool again with the same arguments to go on. Don't try another way.";

/// Whether the call may run. `Err` says why not, in words for the agent.
pub(crate) async fn check(who: &Who, tool: &str, args: &Value) -> Result<(), String> {
    if !on() {
        return Ok(());
    }
    prepare();
    if free(tool) {
        return Ok(());
    }
    let step = crate::computer::as_step(&who.id, opens(tool, args), who.before, checked(who, tool, args));
    crate::grants::ACTOR.scope(who.actor(), step).await.map_err(|r| r.0)
}

/// Whether a call starts by opening something: that doesn't go by what was on the screen.
fn opens(tool: &str, args: &Value) -> bool {
    let first = args["steps"].as_array().into_iter().flatten().filter_map(|s| s["tool"].as_str()).find(|t| *t != "pause" && !crate::mcp::looks_only(t));
    tool == "open" || (tool == "batch" && first == Some("open"))
}

async fn checked(who: &Who, tool: &str, args: &Value) -> Result<(), Refused> {
    let (args, call) = call_of(tool, args);
    may_act_on_a_yes().await?;
    if let Some(no) = book(|b| b.find(&who.id, &call).filter(|h| matches!(h.state, State::No(_))).map(|h| h.sight.clone())) {
        let steps = crate::chats::look_again(tool, &args).await;
        // The same call can be another step by now: something else is at that point.
        if sight(tool, &args, steps).await != no {
            book(|b| b.held.retain(|h| h.who != who.id || h.call != call || !matches!(h.state, State::No(_))));
        }
    }
    if book(|b| b.find(&who.id, &call).is_some()) {
        return settle(who, tool, &args, &call).await;
    }
    if book(|b| b.waiting(&who.id)) {
        return Err(Refused("Another step of yours is still waiting for the person. Do nothing else on the computer until it's answered: call that step again with the same arguments.".into()));
    }
    // Not a step the person was asked about: one planned before they used the computer goes no further.
    may_act(false).await?;
    off_limits(tool, &args).await?;
    let review = crate::chats::review(tool, &args, "(not known)").await;
    if !review.ask {
        // Opening an app is how an agent gets back to what a yes was about.
        if tool != "open" || args["app"].as_str().is_none_or(str::is_empty) {
            book(|b| b.void_yes(&who.id));
        }
        // Stopped while this was judged.
        may_act(false).await?;
        acted();
        return Ok(());
    }
    if tool == "batch" {
        let which = review.steps.last().map(|s| format!(" ({})", cut(s))).unwrap_or_default();
        return Err(Refused(format!(
            "Nothing in this batch ran: a step in it may need the person's yes{which}. Send the steps before it as a batch, then that step in a call of its own. Harmless steps go ahead without a question."
        )));
    }
    let seen = sight(tool, &args, review.steps).await;
    let text = question(&who.name, &seen);
    let posted = book(|b| {
        // Two calls at once: one question.
        if b.waiting(&who.id) {
            return Ok(None);
        }
        if b.asked.iter().filter(|(w, _)| *w == who.id).count() >= MOST_QUESTIONS {
            return Err(Refused("You've asked the person too often. Stop, and tell them in the chat what you still need to do.".into()));
        }
        let (id, reply) = crate::computer::post_ask("confirm", &text, None);
        b.asked.push((who.id.clone(), Instant::now()));
        b.held.push(Held { question: id, who: who.id.clone(), call: call.clone(), sight: seen, state: State::Waiting, missed: 0, until: Instant::now() + ASK_WAIT + NO_LASTS });
        Ok(Some((id, reply)))
    })?;
    if let Some((id, reply)) = posted {
        who.audit(tool, "waiting for the person's yes", true);
        tokio::spawn(async move {
            // Stop says no to everything that's up; that isn't an answer to this.
            let answer = crate::computer::collect(id, reply, ASK_WAIT).await.filter(|_| !crate::computer::status().stopped);
            book(|b| b.answered(id, answer));
        });
    }
    settle(who, tool, &args, &call).await
}

fn question(name: &str, seen: &Sight) -> String {
    let step = cut(&seen.steps.join(", then "));
    let place = seen.place.as_ref().map(|p| format!("In front: {p}.")).unwrap_or_default();
    match seen.version.as_deref() {
        Some(version) if !version.is_empty() => {
            let lines: Vec<String> = version.iter().take(MOST_LINES).map(|l| cut(l)).collect();
            let more = version.len().saturating_sub(MOST_LINES);
            let more = if more > 0 { format!("\n… and {more} more") } else { String::new() };
            format!("{name} wants to do this: {step}.\n{}{more}\n{place}", lines.join("\n")).trim_end().into()
        }
        _ => format!("{name} wants to do this: {step}. {place}").trim_end().into(),
    }
}

/// Waits a while for the answer to a held step, and lets it through on a yes.
async fn settle(who: &Who, tool: &str, args: &Value, call: &str) -> Result<(), Refused> {
    let start = Instant::now();
    loop {
        match book(|b| b.find(&who.id, call).map(|h| h.state.clone())) {
            Some(State::Waiting) if start.elapsed() < HOLD => tokio::time::sleep(Duration::from_millis(200)).await,
            Some(State::Yes) => break,
            Some(State::No(note)) => {
                who.audit(tool, "the person said no", false);
                let note = note.map(|n| format!(" They said: {n}")).unwrap_or_default();
                return Err(Refused(format!("The person said no, so this step hasn't happened.{note} Don't do it another way.")));
            }
            Some(State::Waiting) => return Err(Refused(WAITING.into())),
            // Another call used its yes, or nobody answered.
            None => {
                may_act(true).await?;
                return Err(Refused("Nobody answered in time, or another call went ahead with it. Look at the screen before you go on.".into()));
            }
        }
    }
    let Some(mut yes) = book(|b| b.take_yes(&who.id, call)) else {
        return Err(Refused("Another call went ahead with this step.".into()));
    };
    let again = async {
        // They may have used this computer to answer, and it must not be stopped by now.
        may_act_on_a_yes().await?;
        crate::computer::saw(&who.id, epoch_ms());
        off_limits(tool, args).await?;
        let steps = crate::chats::look_again(tool, args).await;
        let now = sight(tool, args, steps).await;
        if now != yes.sight {
            yes.missed += 1;
            // Another text, person or amount is another thing to say yes to.
            if now.version.is_some() && now.steps == yes.sight.steps && now.place == yes.sight.place {
                yes.missed = MOST_MISSES;
                return Err(Refused("The person said yes, but what this would send or buy has changed since they were asked, so it hasn't happened. Look at the screen. If it's what they want, call the same tool again: they'll be asked about the new version.".into()));
            }
            let place = yes.sight.place.as_deref().unwrap_or("what was in front");
            return Err(Refused(format!("The person said yes, but the screen has changed since they were asked, so this step hasn't happened. Bring back {place} with `open`, then call the same tool again.")));
        }
        Ok(())
    }
    .await;
    if let Err(why) = again {
        // Still good if things come back soon. If not (a window's title that counts, say), it's
        // asked about anew.
        if yes.missed < MOST_MISSES {
            book(|b| b.held.push(yes));
        }
        return Err(why);
    }
    who.audit(tool, "the person said yes", true);
    acted();
    Ok(())
}

/// Refuses what the agent may not touch at all, so that nobody is asked about it.
async fn off_limits(tool: &str, args: &Value) -> Result<(), Refused> {
    use crate::grants::{Target, check_input};
    let target = match tool {
        "click" => {
            let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) else { return Ok(()) };
            let display = args["display"].as_u64().map(|d| d as u32);
            let Some((x, y)) = crate::computer::global(display, x, y).await else { return Ok(()) };
            Target::Point(x, y)
        }
        "type_text" | "press_keys" => Target::Keys,
        _ => return Ok(()),
    };
    let actor = crate::grants::current();
    let checked = tokio::task::spawn_blocking(move || crate::grants::ACTOR.sync_scope(actor, || check_input(target))).await;
    checked.map_err(|e| Refused(e.to_string()))?.map_err(Refused)
}

/// A call from `glass mcp`, before it runs: `{"tool", "args", "run", "name"}`.
pub(crate) async fn review_own(call: &Value) -> Result<Value, Refused> {
    let who = Who::own(call["run"].as_str().unwrap_or(""), call["name"].as_str().unwrap_or(""), call["before"] == true);
    let tool = call["tool"].as_str().unwrap_or("");
    check(&who, tool, &call["args"]).await.map(|()| json!({ "go": true, "at": epoch_ms() })).map_err(Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(question: u64, who: &str, call: &str) -> Held {
        let sight = Sight { steps: vec!["Click button \"Send\"".into()], version: None, place: None };
        Held { question, who: who.into(), call: call.into(), sight, state: State::Waiting, missed: 0, until: Instant::now() + ASK_WAIT }
    }
    fn yes() -> Option<Answer> {
        Some(Answer { ok: true, note: None })
    }

    #[test]
    fn a_yes_is_for_one_agent_one_call_once() {
        let mut b = Book::default();
        b.held.push(held(1, "a", "send"));
        assert!(b.take_yes("a", "send").is_none(), "not before the answer");
        assert!(b.waiting("a") && !b.waiting("b"));
        b.answered(1, yes());
        assert!(b.take_yes("b", "send").is_none() && b.take_yes("a", "delete").is_none());
        assert!(b.take_yes("a", "send").is_some());
        assert!(b.take_yes("a", "send").is_none(), "used");
    }

    #[test]
    fn acting_voids_a_yes_but_not_a_no_or_anothers() {
        let mut b = Book::default();
        b.held.extend([held(1, "a", "send"), held(2, "a", "delete"), held(3, "b", "send")]);
        b.answered(1, yes());
        b.answered(2, Some(Answer { ok: false, note: None }));
        b.answered(3, yes());
        b.void_yes("a");
        assert!(b.find("a", "send").is_none());
        assert!(matches!(b.find("a", "delete").unwrap().state, State::No(_)));
        assert!(b.take_yes("b", "send").is_some());
    }

    #[test]
    fn a_yes_runs_out_and_silence_is_never_one() {
        let mut b = Book::default();
        b.held.extend([held(1, "a", "send"), held(2, "a", "buy")]);
        b.answered(1, yes());
        let left = b.held[0].until.saturating_duration_since(Instant::now());
        assert!(left <= YES_LASTS && left > YES_LASTS - Duration::from_secs(5));
        b.answered(2, None);
        assert!(b.find("a", "buy").is_none());
    }

    #[test]
    fn the_same_call_is_known_by_what_it_does() {
        let one = json!({"x": 1, "y": 2, "screenshot_after": true, "machine": "mini"});
        assert_eq!(call_of("click", &one).1, call_of("click", &json!({"y": 2, "x": 1})).1);
        let nested = |step: &str| call_of("batch", &serde_json::from_str(&format!("{{\"steps\": [{step}]}}")).unwrap()).1;
        assert_eq!(nested(r#"{"tool": "click", "x": 1}"#), nested(r#"{"x": 1, "tool": "click"}"#));
        assert_ne!(call_of("click", &one).1, call_of("click", &json!({"x": 1, "y": 3})).1);
        assert_ne!(call_of("click", &one).1, call_of("move_pointer", &one).1);
    }

    #[test]
    fn a_question_says_the_whole_step_or_how_much_is_missing() {
        let mut seen = Sight { steps: vec!["Click button \"Send\"".into()], version: None, place: Some("Mail".into()) };
        assert_eq!(question("Claude", &seen), "Claude wants to do this: Click button \"Send\". In front: Mail.");
        seen.version = Some(vec!["To: Sam".into(), "Message: Running late".into()]);
        assert_eq!(question("Claude", &seen), "Claude wants to do this: Click button \"Send\".\nTo: Sam\nMessage: Running late\nIn front: Mail.");
        seen.version = Some(vec!["Amount: $1".into(); 12]);
        assert!(question("Claude", &seen).contains("\n… and 2 more\nIn front"));
        let long = plainly("run_command", &json!({"command": "x".repeat(2000)}));
        assert!(cut(&long).ends_with("(2015 characters in all)"), "{}", cut(&long));
        // Typed where nobody can tell what it is: how much, not what.
        assert!(!plainly("type_text", &json!({"text": "hunter2"})).contains("hunter2"));
        // The step's own words win over the call's.
        let s = said("click", &json!({"x": 1, "y": 1}), vec!["Click button \"Buy\"".into()]);
        assert_eq!(s, ["Click button \"Buy\""]);
        assert!(said("drag", &json!({"from_x": 1}), vec!["Use drag".into()])[0].starts_with("Drag from 1"));
    }

    #[test]
    fn a_call_that_opens_something_first_starts_anew() {
        assert!(opens("open", &json!({"app": "Notes"})) && !opens("click", &json!({"x": 1})));
        let batch = |first: &str| opens("batch", &json!({"steps": [{"tool": "snapshot"}, {"tool": "pause"}, {"tool": first}, {"tool": "open"}]}));
        assert!(batch("open") && !batch("press_keys"));
    }

    #[test]
    fn only_looking_and_asking_are_free() {
        for t in ["screenshot", "snapshot", "wait_for_change", "confirm", "request_help", "check_answer"] {
            assert!(free(t), "{t}");
        }
        for t in ["click", "drag", "press", "set_value", "type_text", "press_keys", "open", "batch", "run_command", "app_link", "new_tool"] {
            assert!(!free(t), "{t}");
        }
    }
}
