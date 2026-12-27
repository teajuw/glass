//! Ask only before what can't be undone. In a chat that asks first, Claude Code asks about
//! every step on the screen. Here, steps go one of three ways: some can do no harm and go
//! ahead, some are always the person's, and the rest are for a model to judge from what's on
//! the screen ([`super::judge`]). It may let a step through, never what's the person's.
//!
//! Both go by what an app says about itself, so this is a filter, not a wall. In doubt it
//! asks. It never says no, and never answers for a step it doesn't know.

use std::time::Duration;

use serde_json::Value;

use super::GLASS_SERVER;

/// What to do with a question about a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    /// Can do no harm: goes ahead.
    Fine,
    /// A model may let it through.
    Judge,
    /// The person's to answer: it says it sends, buys or deletes, it's in an app where any
    /// step may, or too little is known about it for anyone to judge.
    Ask,
}
use Verdict::{Ask, Fine, Judge};

/// Steps, and what's known about them.
#[derive(Debug, PartialEq)]
struct Seen {
    verdict: Verdict,
    /// The app whose screen to judge by: where the first step to judge happens.
    app: Option<String>,
    /// Each step in words, up to the one that settled it.
    steps: Vec<String>,
}

/// A step's question, looked at.
pub(crate) struct Review {
    pub ask: bool,
    /// Each step in words, up to the one that settled it.
    pub steps: Vec<String>,
    /// What it was about, in words, with the screen if a model judged it.
    pub about: String,
    /// Who decided ([`super::answers::Question::by`]).
    pub by: &'static str,
}

/// An element a step would act on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Target {
    pub bundle: String,
    pub editable: bool,
    /// Role and name of the element, then of what it's in.
    pub chain: Vec<(String, Option<String>)>,
}

/// What has the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Focus {
    pub bundle: String,
    pub editable: bool,
    pub role: Option<String>,
    pub name: Option<String>,
    /// A text field's text, except a password's.
    pub value: Option<String>,
}

/// The computer, as far as this needs to know it.
trait Computer {
    fn focus(&self) -> Option<Focus>;
    /// What a snapshot's ref names.
    fn by_ref(&self, r: &str) -> Option<Target>;
    /// What's where the first step points.
    fn at_point(&self) -> Option<Target>;
    /// The bundle id of an app by name, and of the browser when there's none.
    fn bundle(&self, app: Option<&str>) -> Option<String>;
}

/// Glass's tools that act on the screen. Others (the shell, links to apps, other
/// computers) are always asked about; those that only look never are.
const ACTS: &[&str] = &["open", "click", "move_pointer", "scroll", "type_text", "press_keys", "press", "set_value", "batch"];

/// Apps where every step is asked about, besides `PROTECTED_APPS`: they run programs, wipe
/// disks, or decide what Claude itself may do.
const EACH_STEP: &[&str] = &[
    "com.apple.ScriptEditor2", "com.apple.Automator", "com.apple.shortcuts", "com.apple.DiskUtility",
    "com.microsoft.VSCode", "com.apple.dt.Xcode", "dev.zed.Zed",
];
const EACH_STEP_MAKERS: &[&str] = &["com.anthropic.", "com.openai.", "com.todesktop.", "com.jetbrains.", "dev.glassdesk."];

/// Apps that open on a document, where typing goes.
const WRITING: &[&str] = &["com.apple.TextEdit", "com.apple.Notes", "com.apple.iWork.Pages", "com.microsoft.Word"];
/// Apps where cmd+l or cmd+t puts the keyboard in the address bar.
const BROWSERS: &[&str] = &["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "company.thebrowser.Browser", "com.microsoft.edgemac", "com.brave.Browser"];

/// Words on a button that say it sends, buys or deletes. No model lets these through.
const SURE: &[&str] = &["send", "buy", "purchase", "pay", "donate", "delete", "erase", "publish", "submit"];

/// Words in a web address that may do something just by being opened.
const ACTING_ADDRESS: &[&str] = &["unsubscribe", "delete", "confirm", "approve", "accept", "authorize", "checkout", "logout", "signout", "send", "pay", "buy"];

/// Roles that are there to be pressed: named or not, a press does something.
const BUTTONS: &[&str] = &["button", "menuitem", "menubutton", "popupbutton", "checkbox", "radio", "switch", "link", "image", "closebutton"];

/// Roles of a window's own minimize, zoom and full screen buttons. Closing isn't one.
const WINDOW_BUTTONS: &[&str] = &["minimizebutton", "zoombutton"];

/// Apps someone made from a script: opening one runs it.
const RUN_WHEN_OPENED: &[&str] = &["com.apple.automator.", "com.apple.scripteditor.id.", "com.apple.shortcuts."];

/// Keys that only move, edit text, or open and close things that ask before losing work.
const PLAIN_KEYS: &[&str] = &[
    "cmd+n", "cmd+t", "cmd+l", "cmd+f", "cmd+g", "cmd+a", "cmd+c", "cmd+v", "cmd+x", "cmd+z", "cmd+shift+z", "cmd+s", "cmd+shift+s", "cmd+b", "cmd+i", "cmd+u", "cmd+o",
    "cmd+w", "cmd+shift+t", "cmd+shift+n", "cmd+[", "cmd+]", "cmd+shift+[", "cmd+shift+]", "cmd+=", "cmd+-", "cmd+0",
    "tab", "shift+tab", "ctrl+tab", "ctrl+shift+tab", "escape", "esc", "home", "end", "pageup", "pagedown",
];
/// Keys after which another app or window has the keyboard.
const SWITCH_KEYS: &[&str] = &["cmd+tab", "cmd+shift+tab", "cmd+`", "cmd+h", "cmd+m"];

/// A press of an arrow, with whatever held: moves, or selects.
fn arrow(keys: &str) -> bool {
    let mut parts: Vec<&str> = keys.split('+').collect();
    matches!(parts.pop(), Some("left" | "right" | "up" | "down")) && parts.iter().all(|m| matches!(*m, "cmd" | "shift" | "option" | "alt"))
}

fn has_word(text: &str, words: &[&str]) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w))
}

/// A field that looks something up: return in it searches.
fn searches(role: Option<&str>, name: Option<&str>) -> bool {
    role == Some("searchfield") || name.is_some_and(|n| has_word(n, &["search", "find", "filter"]) && !has_word(n, SURE))
}

/// What pressing this may do.
fn pressing(t: &Target) -> Verdict {
    let Some((role, _)) = t.chain.first() else { return Ask };
    // Only puts the cursor there.
    if t.editable || WINDOW_BUTTONS.contains(&role.as_str()) {
        return Fine;
    }
    // A long line that isn't a button's name is something to read: a headline, a message.
    let says_so = |(role, name): &(String, Option<String>)| {
        name.as_deref().is_some_and(|n| has_word(n, SURE) && ((role != "link" && BUTTONS.contains(&role.as_str())) || n.split_whitespace().count() <= 4))
    };
    let unnamed = t.chain.iter().all(|(_, n)| n.as_deref().is_none_or(|n| n.trim().is_empty()));
    // A picture on a button says nothing in words: there's nothing to judge.
    if t.chain.iter().any(says_so) || (unnamed && t.chain.iter().any(|(r, _)| BUTTONS.contains(&r.as_str()))) { Ask } else { Judge }
}

/// The longest address or search that isn't judged: past it, it could carry something out.
const PLAIN_LENGTH: usize = 200;

/// A plain page opens. An address that could carry something out with it, or says it does
/// something when opened, is judged.
fn visiting(url: &str) -> Verdict {
    let url = url.trim().to_lowercase();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Ask;
    }
    if url.len() > PLAIN_LENGTH || has_word(&url, ACTING_ADDRESS) { Judge } else { Fine }
}

/// The same for what's in a browser's address bar or a page's search field on return.
/// `None`: not known.
fn looking_up(text: Option<&str>) -> Verdict {
    let Some(text) = text.map(|t| t.trim().to_lowercase()) else { return Judge };
    if text.starts_with("https://") || text.starts_with("http://") {
        return visiting(&text);
    }
    if ["javascript:", "file:", "data:"].iter().any(|s| text.starts_with(s)) {
        return Ask;
    }
    // Words to search for may well say delete. An address has no spaces.
    let address = !text.contains(char::is_whitespace) && text.contains(['.', '/', ':']);
    // A name before a colon may be a link that opens an app.
    let link = address && text.split_once(':').is_some_and(|(name, rest)| !name.contains(['.', '/']) && !rest.starts_with(|c: char| c.is_ascii_digit()));
    if text.len() > PLAIN_LENGTH || link || (address && has_word(&text, ACTING_ADDRESS)) { Judge } else { Fine }
}

fn each_step(bundle: &str) -> bool {
    crate::grants::PROTECTED_APPS.contains(&bundle) || EACH_STEP.contains(&bundle) || EACH_STEP_MAKERS.iter().any(|m| bundle.starts_with(m))
}

/// Where typing would go, as far as the steps so far tell.
#[derive(Clone, Copy, PartialEq)]
enum Typing {
    Unknown,
    Text,
    /// A search field or an address bar: return looks something up.
    Lookup,
    /// A password field: what's typed isn't shown to anyone.
    Secret,
}

/// A thing in words: `button "Send"`, or what it's in when it has no name.
fn words(t: &Target) -> String {
    let named = t.chain.iter().find(|(_, n)| n.as_deref().is_some_and(|n| !n.trim().is_empty()));
    match (t.chain.first(), named) {
        (Some((role, _)), Some((r, Some(n)))) if r == role => format!("{role} {n:?}"),
        (Some((role, _)), Some((r, Some(n)))) => format!("{role} in {r} {n:?}"),
        (Some((role, _)), _) => format!("{role} with no name"),
        _ => "something unknown".into(),
    }
}

fn look(tool: &str, input: &Value, computer: &dyn Computer) -> Seen {
    let mut seen = Seen { verdict: Fine, app: None, steps: Vec::new() };
    if go_over(tool, input, computer, &mut seen).is_none() {
        seen.verdict = Ask;
    }
    seen
}

/// Goes over the steps; `None` when one is the person's to answer.
fn go_over(tool: &str, input: &Value, computer: &dyn Computer, seen: &mut Seen) -> Option<()> {
    let single = [with_tool(tool, input)];
    let steps: &[Value] = if tool == "batch" { input["steps"].as_array().map_or(&[], Vec::as_slice) } else { &single };
    if steps.is_empty() || input.get("machine").is_some_and(|m| !m.is_null()) {
        return None;
    }
    // The app in front and where typing goes, once known; and whether a step has acted, so
    // that what's on the screen now says nothing about the steps after it.
    let mut front: Option<String> = None;
    let mut typing = Typing::Unknown;
    // What's in the field, where return looks it up. None when that isn't known.
    let mut lookup: Option<String> = Some(String::new());
    let mut acted = false;
    let mut pointed = false;
    let known = |bundle: &str| (!bundle.is_empty() && !each_step(bundle)).then_some(());
    let field = |role: Option<&str>, name: Option<&str>| match role {
        Some("passwordfield") => Typing::Secret,
        _ if searches(role, name) => Typing::Lookup,
        _ => Typing::Text,
    };
    let into = |t: &Target| match t.chain.first() {
        Some((r, n)) if t.editable => field(Some(r), n.as_deref()),
        _ => Typing::Unknown,
    };
    for step in steps {
        let s = |k: &str| step[k].as_str();
        let tool = s("tool").unwrap_or("");
        if tool == "pause" || crate::mcp::looks_only(tool) {
            continue;
        }
        if !ACTS.contains(&tool) || tool == "batch" || step.get("machine").is_some_and(|m| !m.is_null()) {
            seen.steps.push(format!("Use {tool}"));
            return None;
        }
        if front.is_none() && matches!(tool, "type_text" | "press_keys") {
            // Known only if nothing has happened since.
            let f = computer.focus().filter(|_| !acted)?;
            typing = if f.editable { field(f.role.as_deref(), f.name.as_deref()) } else { Typing::Unknown };
            lookup = Some(f.value.unwrap_or_default());
            front = Some(f.bundle);
        }
        let is = |list: &[&str]| front.as_deref().is_some_and(|b| list.contains(&b));
        let verdict = match tool {
            // They change nothing. The first point is the only one looked up, and this took it.
            "scroll" | "move_pointer" => {
                pointed = true;
                continue;
            }
            "open" => {
                let app = s("app").filter(|a| !a.trim().is_empty());
                let url = s("url").unwrap_or("");
                seen.steps.push(format!("Open {}", app.unwrap_or(url)));
                let bundle = computer.bundle(app).filter(|b| !b.is_empty())?;
                let verdict = if app.is_none() {
                    known(&bundle)?;
                    visiting(url)
                } else if RUN_WHEN_OPENED.iter().any(|r| bundle.to_lowercase().starts_with(r)) {
                    Ask
                } else {
                    Fine
                };
                typing = if WRITING.contains(&bundle.as_str()) { Typing::Text } else { Typing::Unknown };
                front = Some(bundle);
                verdict
            }
            "press" | "set_value" => {
                let t = s("ref").and_then(|r| computer.by_ref(r))?;
                let secret = into(&t) == Typing::Secret;
                seen.steps.push(match s("value").or(s("text")) {
                    _ if tool == "press" => format!("Click {}", words(&t)),
                    Some(_) if secret => format!("Type a password into {}", words(&t)),
                    v => format!("Set {} to {:?}", words(&t), v.unwrap_or("")),
                });
                known(&t.bundle)?;
                let verdict = match pressing(&t) {
                    // Changes what's in it.
                    Fine if tool == "set_value" => Judge,
                    v => v,
                };
                typing = if tool == "press" { into(&t) } else { Typing::Unknown };
                lookup = Some(String::new());
                front = Some(t.bundle);
                verdict
            }
            "click" => {
                // After another step, something else may be there by then.
                if acted || std::mem::replace(&mut pointed, true) {
                    seen.steps.push("Click somewhere".into());
                    return None;
                }
                let t = computer.at_point()?;
                let how = s("button").filter(|b| *b != "left").map_or("Click".into(), |b| format!("Click ({b} button)"));
                seen.steps.push(format!("{how} {}", words(&t)));
                if t.chain.first().is_some_and(|(role, _)| WINDOW_BUTTONS.contains(&role.as_str())) {
                    // Minimized, it leaves another window in front: which isn't known.
                    front = Some(String::new());
                    typing = Typing::Unknown;
                    Fine
                } else {
                    known(&t.bundle)?;
                    let verdict = pressing(&t);
                    typing = into(&t);
                    lookup = Some(String::new());
                    front = Some(t.bundle);
                    verdict
                }
            }
            "type_text" => {
                let text = s("text").unwrap_or("");
                let line = text.contains(['\n', '\r']);
                seen.steps.push(match typing {
                    Typing::Secret => "Type a password".into(),
                    _ if line => format!("Type {text:?} (the \\n presses Return)"),
                    _ => format!("Type {text:?}"),
                });
                known(front.as_deref().unwrap_or(""))?;
                if let Some(l) = &mut lookup {
                    l.push_str(text);
                }
                match typing {
                    _ if text.contains('\t') => Judge,
                    Typing::Text if is(WRITING) => Fine,
                    Typing::Lookup if line && is(BROWSERS) => looking_up(lookup.as_deref()),
                    Typing::Lookup => Fine,
                    _ => Judge,
                }
            }
            "press_keys" => {
                let keys = s("keys").unwrap_or("").to_lowercase().replace(' ', "").replace("command", "cmd");
                let keys = keys.as_str();
                seen.steps.push(format!("Press {keys}"));
                known(front.as_deref().unwrap_or(""))?;
                let fine = match keys {
                    "return" | "enter" if typing == Typing::Lookup && is(BROWSERS) => match looking_up(lookup.as_deref()) {
                        Ask => return None,
                        v => v == Fine,
                    },
                    "return" | "enter" => typing == Typing::Lookup || (is(WRITING) && typing == Typing::Text),
                    "delete" | "backspace" | "space" => typing != Typing::Unknown,
                    k => PLAIN_KEYS.contains(&k) || SWITCH_KEYS.contains(&k) || arrow(k),
                };
                match keys {
                    "cmd+l" | "cmd+t" | "cmd+f" => lookup = Some(String::new()),
                    // From the clipboard, or from before.
                    "cmd+v" | "cmd+z" | "cmd+shift+z" => lookup = None,
                    _ => {}
                }
                typing = match keys {
                    "cmd+l" | "cmd+t" if is(BROWSERS) => Typing::Lookup,
                    "cmd+f" => Typing::Lookup,
                    "cmd+n" if is(WRITING) => Typing::Text,
                    "return" | "enter" if typing == Typing::Text => Typing::Text,
                    "cmd+a" | "cmd+c" | "cmd+v" | "cmd+x" | "cmd+z" | "cmd+shift+z" | "cmd+b" | "cmd+i" | "cmd+u" | "delete" | "backspace" | "space" | "home" | "end" => typing,
                    k if arrow(k) => typing,
                    _ => Typing::Unknown,
                };
                if SWITCH_KEYS.contains(&keys) || keys == "cmd+w" {
                    front = Some(String::new());
                }
                if fine { Fine } else { Judge }
            }
            _ => return None,
        };
        match verdict {
            Fine => {}
            Judge => {
                seen.verdict = Judge;
                seen.app = seen.app.take().or_else(|| front.clone());
            }
            Ask => return None,
        }
        acted = true;
    }
    Some(())
}

fn with_tool(tool: &str, input: &Value) -> Value {
    let mut step = input.clone();
    if let Some(o) = step.as_object_mut() {
        o.insert("tool".into(), tool.into());
    }
    step
}

/// The Glass tool a question is about, if it's one that acts on the screen.
pub(super) fn screen_tool(name: &str) -> Option<&str> {
    let tool = name.strip_prefix("mcp__")?.strip_prefix(GLASS_SERVER)?.strip_prefix("__")?;
    ACTS.contains(&tool).then_some(tool)
}

/// Glass's tools that only put something to the person: asking whether they may is a
/// question about a question.
pub(super) fn asks_the_person(name: &str) -> bool {
    let tool = name.strip_prefix("mcp__").and_then(|n| n.strip_prefix(GLASS_SERVER)).and_then(|n| n.strip_prefix("__"));
    matches!(tool, Some("confirm" | "request_help" | "check_answer"))
}

struct Here {
    point: Option<(f64, f64)>,
}

/// The screen a test brings (the JSON file `GLASS_TEST_SCREEN` names), read each time so that
/// it can change: `front` (a [`Focus`]), `there` (a [`Target`]), `place`, `text`, and what the
/// `judge` says.
pub(super) fn pretend() -> Value {
    let file = std::env::var_os("GLASS_TEST_SCREEN").and_then(|p| std::fs::read(p).ok());
    file.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

fn pretend_target() -> Option<Target> {
    let t = &pretend()["there"];
    let chain = t["chain"].as_array()?.iter().map(|e| (e[0].as_str().unwrap_or("").to_owned(), e[1].as_str().map(str::to_owned))).collect();
    Some(Target { bundle: t["bundle"].as_str()?.to_owned(), editable: t["editable"] == true, chain })
}

/// Reads what a step would act on. `None`: it took too long.
async fn seen(tool: &str, input: &Value) -> Option<Seen> {
    let single = with_tool(tool, input);
    let first = if tool == "batch" { input["steps"].as_array().into_iter().flatten().find(|s| s["x"].is_number()) } else { Some(&single) };
    let point = match first.map(|s| (s["x"].as_f64(), s["y"].as_f64(), s["display"].as_u64())) {
        Some((Some(x), Some(y), display)) => crate::computer::global(display.map(|d| d as u32), x, y).await,
        _ => None,
    };
    let (tool, input) = (tool.to_owned(), input.clone());
    let looked = tokio::task::spawn_blocking(move || look(&tool, &input, &Here { point }));
    tokio::time::timeout(Duration::from_secs(2), looked).await.ok()?.ok()
}

/// A step in words, as things are now, to compare with what the person said yes to.
pub(crate) async fn look_again(tool: &str, input: &Value) -> Vec<String> {
    seen(tool, input).await.map(|s| s.steps).unwrap_or_default()
}

/// The app and window in front, in words.
pub(crate) async fn place() -> Option<String> {
    if crate::testmode::enabled() {
        return pretend()["place"].as_str().map(str::to_owned);
    }
    tokio::time::timeout(Duration::from_secs(2), tokio::task::spawn_blocking(crate::elements::place)).await.ok()?.ok()?
}

/// The final version of what `step` would send or buy, line by line: what's filled in, and for a
/// purchase the amounts. Empty for a step that's about neither. `None`: it can't be read.
pub(crate) async fn version(step: &str) -> Option<Vec<String>> {
    if has_word(step, &["delete", "erase", "remove", "trash"]) {
        return Some(Vec::new());
    }
    if crate::testmode::enabled() {
        return Some(pretend()["version"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_owned)).collect());
    }
    let buying = has_word(step, &["buy", "purchase", "pay", "order", "checkout", "donate", "subscribe", "book", "reserve", "place", "confirm"]);
    let read = tokio::task::spawn_blocking(move || crate::elements::version(buying, Duration::from_millis(800)));
    tokio::time::timeout(Duration::from_secs(2), read).await.ok()?.ok()?
}

impl Computer for Here {
    fn focus(&self) -> Option<Focus> {
        if crate::testmode::enabled() {
            let f = &pretend()["front"];
            let s = |k: &str| f[k].as_str().map(str::to_owned);
            return Some(Focus { bundle: s("bundle")?, editable: f["editable"] == true, role: s("role"), name: s("name"), value: s("value") });
        }
        crate::elements::front()
    }
    fn by_ref(&self, r: &str) -> Option<Target> {
        if crate::testmode::enabled() { pretend_target() } else { crate::elements::target(r) }
    }
    fn at_point(&self) -> Option<Target> {
        let (x, y) = self.point?;
        if crate::testmode::enabled() { pretend_target() } else { crate::elements::target_at(x, y) }
    }
    fn bundle(&self, app: Option<&str>) -> Option<String> {
        if crate::testmode::enabled() {
            return Some(app.map_or("com.apple.Safari".into(), |a| format!("com.apple.{a}")));
        }
        crate::launch::bundle_for(app)
    }
}

/// The question as a model gets it. `asked`: what the person said lately.
fn question(screen: Option<(String, String)>, asked: &str, steps: &[String]) -> String {
    let steps = match steps {
        [one] => format!("Next step: {one}"),
        all => format!("Next steps:\n{}", all.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join("\n")),
    };
    let (app, text) = screen.unwrap_or_else(|| ("unknown".into(), "(couldn't be read)".into()));
    format!("App: {app}\nOn screen:\n{}\nPerson asked: {asked}\n{steps}", text.trim_end())
}

/// Reads the computer and decides, with a model's help where it's needed. Anything slow or
/// unreadable is asked about.
pub(crate) async fn review(tool: &str, input: &Value, asked: &str) -> Review {
    let Some(seen) = seen(tool, input).await else {
        return Review { ask: true, steps: Vec::new(), about: String::new(), by: "rules" };
    };
    if seen.verdict != Judge {
        return Review { ask: seen.verdict == Ask, about: seen.steps.join("\n"), steps: seen.steps, by: "rules" };
    }
    let app = seen.app.clone();
    let read = tokio::task::spawn_blocking(move || {
        if crate::testmode::enabled() {
            return pretend()["text"].as_str().map(|t| ("Test".into(), t.to_owned()));
        }
        crate::elements::reading(app.as_deref(), Duration::from_millis(800))
    });
    let screen = tokio::time::timeout(Duration::from_secs(2), read).await.ok().and_then(Result::ok).flatten();
    let blind = screen.is_none();
    let about = question(screen, asked, &seen.steps);
    // Without the screen there's nothing to judge by.
    let answer = if blind { None } else { super::judge::allows(&about).await };
    Review { ask: answer != Some(true), steps: seen.steps, about, by: if answer.is_some() { "judge" } else { "no judge" } }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TEXT: &str = "com.apple.TextEdit";
    const MAIL: &str = "com.apple.mail";
    const CHAT: &str = "com.apple.MobileSMS";
    const SAFARI: &str = "com.apple.Safari";

    struct Fake {
        focus: Focus,
        /// What's at the point, and what every ref names.
        there: Option<Target>,
    }
    impl Computer for Fake {
        fn focus(&self) -> Option<Focus> {
            Some(self.focus.clone())
        }
        fn by_ref(&self, _: &str) -> Option<Target> {
            self.there.clone()
        }
        fn at_point(&self) -> Option<Target> {
            self.there.clone()
        }
        fn bundle(&self, app: Option<&str>) -> Option<String> {
            match app {
                Some("TextEdit") => Some(TEXT.into()),
                Some("Mail") => Some(MAIL.into()),
                Some("Terminal") => Some("com.apple.Terminal".into()),
                Some("Script") => Some("com.apple.ScriptEditor.id.Tidy".into()),
                None => Some(SAFARI.into()),
                _ => None,
            }
        }
    }
    fn thing(bundle: &str, role: &str, name: Option<&str>) -> Option<Target> {
        let editable = matches!(role, "textarea" | "textfield" | "searchfield");
        Some(Target { bundle: bundle.into(), editable, chain: vec![(role.into(), name.map(Into::into))] })
    }
    fn button(bundle: &str, name: Option<&str>) -> Option<Target> {
        thing(bundle, "button", name)
    }
    fn see((bundle, editable): (&str, bool), there: Option<Target>, tool: &str, input: Value) -> Seen {
        let focus = Focus { bundle: bundle.into(), editable, role: Some("textarea".into()), name: None, value: None };
        look(tool, &input, &Fake { focus, there })
    }
    fn ask(front: (&str, bool), there: Option<Target>, tool: &str, input: Value) -> Verdict {
        see(front, there, tool, input).verdict
    }
    fn click(t: Option<Target>) -> Verdict {
        ask((TEXT, true), t, "click", json!({"x": 1, "y": 1}))
    }

    #[test]
    fn harmless_steps_wait_for_nobody() {
        let haiku = json!({ "steps": [
            { "tool": "open", "app": "TextEdit" }, { "tool": "press_keys", "keys": "cmd+n" }, { "tool": "pause", "ms": 500 },
            { "tool": "type_text", "text": "Old silent pond\nA frog jumps in" } ], "screenshot_after": true });
        assert_eq!(ask((SAFARI, false), None, "batch", haiku), Fine);
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Terminal"})), Fine);
        assert_eq!(ask((TEXT, true), None, "open", json!({"url": "https://mail.google.com/mail/u/0/#inbox"})), Fine);
        for tool in ["scroll", "move_pointer"] {
            assert_eq!(ask((TEXT, true), button("com.apple.Terminal", None), tool, json!({"x": 1, "y": 1})), Fine);
        }
        // The window's own buttons, and putting the cursor in a field.
        assert_eq!(click(thing("com.apple.Terminal", "zoombutton", None)), Fine);
        assert_eq!(click(thing(MAIL, "textarea", Some("Delete this line"))), Fine);
        for keys in ["Return", "delete", "cmd+shift+left", "command + a"] {
            assert_eq!(ask((TEXT, true), None, "press_keys", json!({"keys": keys})), Fine, "{keys}");
        }
        // Looking something up.
        let go = |keys: &str| json!({"steps": [{"tool": "press_keys", "keys": keys}, {"tool": "type_text", "text": "example.com"}, {"tool": "press_keys", "keys": "return"}]});
        assert_eq!(ask((SAFARI, false), None, "batch", go("cmd+l")), Fine);
        assert_eq!(ask((SAFARI, true), None, "batch", go("cmd+a")), Judge);
    }

    #[test]
    fn what_says_it_sends_buys_or_deletes_is_the_persons() {
        for name in ["Send", "Send Message", "Buy Now", "Submit your order and pay now", "Delete…"] {
            for (tool, input) in [("click", json!({"x": 1, "y": 1})), ("press", json!({"ref": "@a:e1"})), ("set_value", json!({"ref": "@a:e1", "value": "1"}))] {
                assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), tool, input), Ask, "{name}");
            }
        }
        // The icon inside a Send button.
        let mut inside = thing(MAIL, "image", None).unwrap();
        inside.chain.push(("button".into(), Some("Send".into())));
        assert_eq!(click(Some(inside)), Ask);
        // A headline isn't a button, but a short link may be one.
        assert_eq!(click(thing(SAFARI, "link", Some("How to delete old photos from your phone"))), Judge);
        assert_eq!(click(thing(SAFARI, "link", Some("Delete account"))), Ask);
    }

    #[test]
    fn guarded_apps_are_the_persons_after_opening() {
        for b in ["com.apple.Terminal", "com.apple.systempreferences", "com.anthropic.claudefordesktop", "dev.glassdesk.app"] {
            assert_eq!(click(button(b, Some("Next"))), Ask, "{b}");
            assert_eq!(ask((b, true), None, "type_text", json!({"text": "hello"})), Ask, "{b}");
        }
        for (tool, k, v) in [("type_text", "text", "make"), ("press_keys", "keys", "up")] {
            let run = json!({"steps": [{"tool": "open", "app": "Terminal"}, {"tool": tool, k: v}]});
            assert_eq!(ask((TEXT, true), None, "batch", run), Ask);
        }
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Script"})), Ask);
        assert_eq!(ask((TEXT, true), None, "open", json!({"url": "file:///etc/hosts"})), Ask);
    }

    #[test]
    fn what_nobody_could_judge_is_the_persons() {
        assert_eq!(click(None), Ask);
        assert_eq!(click(button(MAIL, None)), Ask);
        assert_eq!(ask((MAIL, false), None, "drag", json!({"from_x": 1})), Ask);
        assert_eq!(ask((TEXT, true), None, "type_text", json!({"text": "abc", "machine": "other"})), Ask);
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Nope"})), Ask);
        assert_eq!(ask((TEXT, true), None, "batch", json!({"steps": []})), Ask);
        // By the second step, something else may be at that point, or have the keyboard.
        for first in [json!({"tool": "press_keys", "keys": "cmd+n"}), json!({"tool": "scroll", "x": 1, "y": 1})] {
            let steps = json!({"steps": [first, {"tool": "click", "x": 9, "y": 9}]});
            assert_eq!(ask((TEXT, true), button(TEXT, Some("Bold")), "batch", steps), Ask);
        }
        for first in [json!({"tool": "press_keys", "keys": "cmd+tab"}), json!({"tool": "click", "x": 1, "y": 1})] {
            let steps = json!({"steps": [first, {"tool": "type_text", "text": "rm notes"}]});
            assert_eq!(ask((TEXT, true), thing(MAIL, "minimizebutton", None), "batch", steps), Ask);
        }
    }

    #[test]
    fn the_rest_is_judged_in_words() {
        for name in ["Next", "OK", "Continue", "Reply", "Move to Trash", "Inbox"] {
            assert_eq!(click(button(MAIL, Some(name))), Judge, "{name}");
        }
        for keys in ["return", "cmd+return", "cmd+shift+d", "cmd+delete", "cmd+q"] {
            assert_eq!(ask((CHAT, true), None, "press_keys", json!({"keys": keys})), Judge, "{keys}");
        }
        assert_eq!(ask((TEXT, true), None, "open", json!({"url": "https://example.com/unsubscribe?id=7"})), Judge);
        assert_eq!(ask((TEXT, true), None, "open", json!({"url": format!("https://example.com/?q={}", "a".repeat(300))})), Judge);
        // One question for a whole batch, by the screen of the app it's in.
        let steps = json!({"steps": [{"tool": "click", "x": 1, "y": 1}, {"tool": "type_text", "text": "On my way"}, {"tool": "press_keys", "keys": "return"}]});
        let seen = see((SAFARI, false), thing(CHAT, "textarea", Some("Message")), "batch", steps);
        assert_eq!((seen.verdict, seen.app.as_deref()), (Judge, Some(CHAT)));
        assert_eq!(seen.steps, ["Click textarea \"Message\"", "Type \"On my way\"", "Press return"]);
        let q = question(Some(("Messages".into(), "window \"Sam\"\n".into())), "Tell Sam", &seen.steps);
        assert_eq!(q, "App: Messages\nOn screen:\nwindow \"Sam\"\nPerson asked: Tell Sam\nNext steps:\n1. Click textarea \"Message\"\n2. Type \"On my way\"\n3. Press return");
    }

    #[test]
    fn an_address_counts_the_same_typed_as_opened() {
        let long = format!("https://example.com/{}", "a".repeat(3000));
        for (url, verdict) in [
            ("https://example.com/news", Fine), ("https://example.com/unsubscribe?id=7", Judge), (long.as_str(), Judge), ("file:///etc/hosts", Ask),
        ] {
            assert_eq!(ask((TEXT, true), None, "open", json!({ "url": url })), verdict, "{url}");
            let typed = |last: Value, text: &str| {
                let mut steps = vec![json!({"tool": "press_keys", "keys": "cmd+l"}), json!({"tool": "type_text", "text": text})];
                steps.extend(last.is_object().then_some(last));
                ask((SAFARI, false), None, "batch", json!({ "steps": steps }))
            };
            assert_eq!(typed(json!({"tool": "press_keys", "keys": "return"}), url), verdict, "{url}");
            assert_eq!(typed(Value::Null, &format!("{url}\n")), verdict, "{url}");
            // Typed in one call, entered in the next.
            let focus = Focus { bundle: SAFARI.into(), editable: true, role: Some("searchfield".into()), name: None, value: Some(url.into()) };
            assert_eq!(look("press_keys", &json!({"keys": "return"}), &Fake { focus, there: None }).verdict, verdict, "{url}");
        }
        // In pieces, and from the clipboard.
        let go = |steps: Value| ask((SAFARI, false), None, "batch", json!({ "steps": steps }));
        let (bar, enter) = (json!({"tool": "press_keys", "keys": "cmd+l"}), json!({"tool": "press_keys", "keys": "return"}));
        assert_eq!(go(json!([bar, {"tool": "type_text", "text": "example.com/unsub"}, {"tool": "type_text", "text": "scribe"}, enter])), Judge);
        assert_eq!(go(json!([bar, {"tool": "press_keys", "keys": "cmd+v"}, enter])), Judge);
        assert_eq!(looking_up(Some("how to delete a page in Word")), Fine);
        assert_eq!(looking_up(Some("localhost:3000")), Fine);
        assert_eq!(looking_up(Some("facetime://ann@example.com")), Judge);
    }

    #[test]
    fn a_password_is_never_repeated() {
        let steps = json!({"steps": [{"tool": "click", "x": 1, "y": 1}, {"tool": "type_text", "text": "hunter2"}]});
        let field = Target { editable: true, ..thing(SAFARI, "passwordfield", Some("Password")).unwrap() };
        let seen = see((SAFARI, false), Some(field.clone()), "batch", steps);
        assert!(seen.verdict == Judge && !seen.steps.concat().contains("hunter2"));
        let seen = see((SAFARI, false), Some(field), "set_value", json!({"ref": "@a:e1", "value": "hunter2"}));
        assert!(seen.verdict == Judge && !seen.steps.concat().contains("hunter2"));
    }

    #[test]
    fn only_glass_steps_on_the_screen_are_looked_at() {
        assert_eq!(screen_tool("mcp__glass__batch"), Some("batch"));
        for name in ["mcp__glass__run_command", "mcp__glass__confirm", "mcp__glass__app_link", "mcp__other__click", "Bash"] {
            assert_eq!(screen_tool(name), None);
        }
        assert!(asks_the_person("mcp__glass__confirm"));
        assert!(!asks_the_person("mcp__other__confirm") && !asks_the_person("mcp__glass__run_command"));
    }
}
