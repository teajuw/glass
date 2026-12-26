//! Ask only before what can't be undone. In a chat that asks first, Claude Code asks about
//! every step on the screen. Here, ordinary steps go ahead, and the person is asked before
//! one that may send, buy, delete or agree to something, and before one that can't be told
//! apart from that.
//!
//! This reads what an app says about itself (names of buttons, what has the keyboard), so
//! it's a filter, not a wall: a button with a harmless name can still do harm. In doubt it
//! asks. It never says no, and never answers for a step it doesn't know.

use std::time::Duration;

use serde_json::Value;

use super::GLASS_SERVER;

/// What to do with a question about a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    /// Ordinary: goes ahead.
    Fine,
    /// May send, buy, delete, agree or let something in, or it's in an app where any step
    /// may. Always the person's to answer.
    Matters,
    /// Can't be told. Asked about too; a model could judge these ([`review`]).
    Unsure,
}
use Verdict::{Fine, Matters, Unsure};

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
/// Others where return never sends anything.
const RETURN_IS_PLAIN: &[&str] = &[
    "com.apple.mail", "com.microsoft.Outlook", "com.apple.reminders", "com.apple.Stickies", "com.apple.iWork.Numbers",
    "com.apple.iWork.Keynote", "com.microsoft.Excel", "com.microsoft.Powerpoint",
];
/// Apps where cmd+l or cmd+t puts the keyboard in the address bar.
const BROWSERS: &[&str] = &["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "company.thebrowser.Browser", "com.microsoft.edgemac", "com.brave.Browser"];

/// Words on a button that may send, buy, delete, agree to something or let something in.
const WEIGHTY: &[&str] = &[
    "send", "sent", "post", "publish", "share", "submit", "reply", "comment", "tweet", "invite", "forward", "call", "dial", "join",
    "buy", "purchase", "pay", "order", "checkout", "place", "book", "reserve", "subscribe", "unsubscribe", "donate", "transfer", "bid", "upgrade", "apply",
    "delete", "remove", "trash", "bin", "erase", "discard", "empty", "clear", "reset", "replace", "overwrite", "block", "revoke", "leave", "quit", "shut", "restart",
    "confirm", "agree", "accept", "approve", "sign", "allow", "authorize", "authorise", "grant", "merge", "deploy", "install", "uninstall", "upload", "run", "schedule",
    "ok", "okay", "yes", "continue", "proceed", "finish", "don't", "don’t",
];

/// Words in a web address that may do one of those just by being opened.
const WEIGHTY_ADDRESS: &[&str] = &["unsubscribe", "delete", "confirm", "approve", "accept", "authorize", "checkout", "logout", "signout"];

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

fn weighty(name: &str) -> bool {
    has_word(name, WEIGHTY)
}

fn has_word(text: &str, words: &[&str]) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').any(|w| words.contains(&w))
}

/// A field that looks something up: return in it searches.
fn searches(role: Option<&str>, name: Option<&str>) -> bool {
    role == Some("searchfield") || name.is_some_and(|n| has_word(n, &["search", "find", "filter"]) && !weighty(n))
}

/// Whether a press of this may do more than an ordinary step.
fn pressing(t: &Target) -> Verdict {
    let Some((role, name)) = t.chain.first() else { return Unsure };
    if t.editable {
        // A document whose own text or title has such a word is still only a text field.
        return if name.as_deref().is_some_and(weighty) { Matters } else { Fine };
    }
    if WINDOW_BUTTONS.contains(&role.as_str()) {
        return Fine;
    }
    // A long line that isn't a button's name is something to read: a headline, a message.
    let label = |(role, name): &(String, Option<String>)| {
        name.as_deref().is_some_and(|n| weighty(n) && ((role != "link" && BUTTONS.contains(&role.as_str())) || n.split_whitespace().count() <= 4))
    };
    if t.chain.iter().any(label) {
        return Matters;
    }
    let unnamed = t.chain.iter().all(|(_, n)| n.as_deref().is_none_or(|n| n.trim().is_empty()));
    if unnamed && t.chain.iter().any(|(r, _)| BUTTONS.contains(&r.as_str())) { Unsure } else { Fine }
}

/// Whether opening this web page may do something by itself, or carry something out with it.
fn visiting(url: &str) -> Verdict {
    let url = url.trim().to_lowercase();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Matters;
    }
    if has_word(&url, WEIGHTY_ADDRESS) {
        return Matters;
    }
    let sent = url.find(['?', '#']).map_or(0, |i| url.len() - i);
    if sent > 200 { Unsure } else { Fine }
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
}

/// `Err` is a reason to ask.
fn judge(tool: &str, input: &Value, computer: &dyn Computer) -> Result<(), Verdict> {
    let single = [with_tool(tool, input)];
    let steps: &[Value] = if tool == "batch" { input["steps"].as_array().map_or(&[], Vec::as_slice) } else { &single };
    if steps.is_empty() || input.get("machine").is_some_and(|m| !m.is_null()) {
        return Err(Unsure);
    }
    // The app in front and where typing goes, once known; and whether a step has acted, so
    // that what's on the screen now says nothing about the steps after it.
    let mut front: Option<String> = None;
    let mut typing = Typing::Unknown;
    let mut acted = false;
    let mut pointed = false;
    let go = |v: Verdict| if v == Fine { Ok(()) } else { Err(v) };
    let used = |bundle: &str| match bundle {
        "" => Err(Unsure),
        b if each_step(b) => Err(Matters),
        _ => Ok(()),
    };
    let field = |t: &Target| match t.chain.first() {
        _ if !t.editable => Typing::Unknown,
        Some((r, n)) if searches(Some(r), n.as_deref()) => Typing::Lookup,
        _ => Typing::Text,
    };
    for step in steps {
        let s = |k: &str| step[k].as_str();
        let tool = s("tool").unwrap_or("");
        if tool == "pause" || crate::mcp::looks_only(tool) {
            continue;
        }
        if !ACTS.contains(&tool) || tool == "batch" || step.get("machine").is_some_and(|m| !m.is_null()) {
            return Err(Unsure);
        }
        if front.is_none() && matches!(tool, "type_text" | "press_keys") {
            // Known only if nothing has happened since.
            let f = computer.focus().filter(|_| !acted).ok_or(Unsure)?;
            typing = match f.editable {
                false => Typing::Unknown,
                true if searches(f.role.as_deref(), f.name.as_deref()) => Typing::Lookup,
                true => Typing::Text,
            };
            front = Some(f.bundle);
        }
        let is = |list: &[&str]| front.as_deref().is_some_and(|b| list.contains(&b));
        match tool {
            // They change nothing.
            "scroll" | "move_pointer" => {
                // The first point is the only one looked up, and this one took it.
                pointed = true;
                continue;
            }
            "open" => {
                let app = s("app").filter(|a| !a.trim().is_empty());
                let bundle = computer.bundle(app).filter(|b| !b.is_empty()).ok_or(Unsure)?;
                if app.is_none() {
                    go(visiting(s("url").unwrap_or("")))?;
                    used(&bundle)?;
                } else if RUN_WHEN_OPENED.iter().any(|r| bundle.to_lowercase().starts_with(r)) {
                    return Err(Matters);
                }
                typing = if WRITING.contains(&bundle.as_str()) { Typing::Text } else { Typing::Unknown };
                front = Some(bundle);
            }
            "press" | "set_value" => {
                let t = s("ref").and_then(|r| computer.by_ref(r)).ok_or(Unsure)?;
                used(&t.bundle)?;
                go(pressing(&t))?;
                typing = if tool == "press" { field(&t) } else { Typing::Unknown };
                front = Some(t.bundle);
            }
            "click" => {
                // After another step, something else may be there by then.
                // Only the first point was looked up.
                if acted || std::mem::replace(&mut pointed, true) {
                    return Err(Unsure);
                }
                let t = computer.at_point().ok_or(Unsure)?;
                go(pressing(&t))?;
                if t.chain.first().is_some_and(|(role, _)| WINDOW_BUTTONS.contains(&role.as_str())) {
                    // Minimized, it leaves another window in front: which isn't known.
                    front = Some(String::new());
                    typing = Typing::Unknown;
                } else {
                    used(&t.bundle)?;
                    typing = field(&t);
                    front = Some(t.bundle);
                }
            }
            "type_text" => {
                used(front.as_deref().unwrap_or(""))?;
                let text = s("text").unwrap_or("");
                // A new line may send, a tab may leave the field, and outside a field a
                // letter or two is a shortcut.
                let line = text.contains(['\n', '\r']) && !is(WRITING) && !is(RETURN_IS_PLAIN);
                if text.contains('\t') || line || (typing == Typing::Unknown && text.chars().count() < 3) {
                    return Err(Unsure);
                }
            }
            "press_keys" => {
                used(front.as_deref().unwrap_or(""))?;
                let keys = s("keys").unwrap_or("").to_lowercase().replace(' ', "").replace("command", "cmd");
                let fine = match keys.as_str() {
                    "return" | "enter" => typing == Typing::Lookup || is(RETURN_IS_PLAIN) || (is(WRITING) && typing == Typing::Text),
                    "delete" | "backspace" | "space" => typing != Typing::Unknown,
                    k => PLAIN_KEYS.contains(&k) || SWITCH_KEYS.contains(&k) || arrow(k),
                };
                if !fine {
                    return Err(Unsure);
                }
                let keys = keys.as_str();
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
            }
            _ => return Err(Unsure),
        }
        acted = true;
    }
    Ok(())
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

impl Computer for Here {
    fn focus(&self) -> Option<Focus> {
        crate::elements::front()
    }
    fn by_ref(&self, r: &str) -> Option<Target> {
        crate::elements::target(r)
    }
    fn at_point(&self) -> Option<Target> {
        let (x, y) = self.point?;
        crate::elements::target_at(x, y)
    }
    fn bundle(&self, app: Option<&str>) -> Option<String> {
        crate::launch::bundle_for(app)
    }
}

/// Reads the computer and decides. Anything slow or unreadable is asked about.
///
/// A fast model that judges steps belongs at the end of this: given an `Unsure`, it may turn
/// it into `Fine`. A `Matters` stays the person's.
pub(super) async fn review(tool: &str, input: &Value) -> Verdict {
    let single = with_tool(tool, input);
    let first = if tool == "batch" { input["steps"].as_array().into_iter().flatten().find(|s| s["x"].is_number()) } else { Some(&single) };
    let point = match first.map(|s| (s["x"].as_f64(), s["y"].as_f64(), s["display"].as_u64())) {
        Some((Some(x), Some(y), display)) => crate::computer::global(display.map(|d| d as u32), x, y).await,
        _ => None,
    };
    let (tool, input) = (tool.to_owned(), input.clone());
    let judged = tokio::task::spawn_blocking(move || judge(&tool, &input, &Here { point }));
    match tokio::time::timeout(Duration::from_secs(2), judged).await {
        Ok(Ok(v)) => v.err().unwrap_or(Fine),
        _ => Unsure,
    }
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
    fn ask((bundle, editable): (&str, bool), there: Option<Target>, tool: &str, input: Value) -> Verdict {
        let focus = Focus { bundle: bundle.into(), editable, role: Some("textarea".into()), name: None };
        judge(tool, &input, &Fake { focus, there }).err().unwrap_or(Fine)
    }
    fn click(t: Option<Target>) -> Verdict {
        ask((TEXT, true), t, "click", json!({"x": 1, "y": 1}))
    }

    #[test]
    fn ordinary_steps_arent_asked_about() {
        let haiku = json!({ "steps": [
            { "tool": "open", "app": "TextEdit" }, { "tool": "press_keys", "keys": "cmd+n" }, { "tool": "pause", "ms": 500 },
            { "tool": "type_text", "text": "Old silent pond\nA frog jumps in" } ], "screenshot_after": true });
        assert_eq!(ask((SAFARI, false), None, "batch", haiku), Fine);
        // A draft email, up to sending it.
        let draft = json!({"steps": [
            {"tool": "open", "app": "Mail"}, {"tool": "press_keys", "keys": "cmd+n"}, {"tool": "type_text", "text": "dana@example.com"},
            {"tool": "press_keys", "keys": "tab"}, {"tool": "type_text", "text": "Hello,\nsee you there."}]});
        assert_eq!(ask((SAFARI, false), None, "batch", draft), Fine);
        assert_eq!(ask((MAIL, true), None, "press_keys", json!({"keys": "cmd+shift+d"})), Unsure);
        // Opening an app does nothing in it, whichever it is. What comes after may.
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Terminal"})), Fine);
        for (tool, k, v) in [("type_text", "text", "make"), ("press_keys", "keys", "up")] {
            let run = json!({"steps": [{"tool": "open", "app": "Terminal"}, {"tool": tool, k: v}]});
            assert_eq!(ask((TEXT, true), None, "batch", run), Matters);
        }
        for tool in ["scroll", "move_pointer"] {
            assert_eq!(ask((TEXT, true), button("com.apple.Terminal", None), tool, json!({"x": 1, "y": 1})), Fine);
        }
    }

    #[test]
    fn buttons_that_matter_are_asked_about() {
        for name in ["Send", "Send Message", "Buy Now", "Place your order and pay now", "Move to Trash", "Delete…", "Don’t Save", "OK"] {
            assert_eq!(click(button(MAIL, Some(name))), Matters, "{name}");
            assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), "press", json!({"ref": "@a:e1"})), Matters, "{name}");
            assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), "set_value", json!({"ref": "@a:e1", "value": "1"})), Matters, "{name}");
        }
        for name in ["Inbox", "Bold", "New Document", "Sender details", "Done", "Archive"] {
            assert_eq!(click(button(MAIL, Some(name))), Fine, "{name}");
        }
        // The icon inside a Send button.
        let mut inside = thing(MAIL, "image", None).unwrap();
        inside.chain.push(("button".into(), Some("Send".into())));
        assert_eq!(click(Some(inside)), Matters);
        // A headline isn't a button, but a short link may be one.
        assert_eq!(click(thing(SAFARI, "link", Some("How to delete old photos from your phone"))), Fine);
        assert_eq!(click(thing(SAFARI, "link", Some("Delete account"))), Matters);
        // The window's own buttons, but not a page's button that calls itself one.
        assert_eq!(click(thing("com.apple.Terminal", "zoombutton", None)), Fine);
        assert_eq!(click(thing("com.apple.Terminal", "button", Some("zoombutton"))), Matters);
    }

    #[test]
    fn what_cant_be_told_is_asked_about() {
        assert_eq!(click(None), Unsure);
        assert_eq!(click(button(MAIL, None)), Unsure);
        // Somewhere blank isn't a button.
        assert_eq!(click(thing(MAIL, "group", None)), Fine);
        assert_eq!(ask((MAIL, false), None, "drag", json!({"from_x": 1})), Unsure);
        assert_eq!(ask((TEXT, true), None, "type_text", json!({"text": "abc", "machine": "other"})), Unsure);
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Nope"})), Unsure);
        assert_eq!(ask((TEXT, true), None, "open", json!({"app": "Script"})), Matters);
        assert_eq!(ask((TEXT, true), None, "batch", json!({"steps": []})), Unsure);
        // By the second step, something else may be at that point, or have the keyboard.
        for first in [json!({"tool": "press_keys", "keys": "cmd+n"}), json!({"tool": "scroll", "x": 1, "y": 1})] {
            let steps = json!({"steps": [first, {"tool": "click", "x": 9, "y": 9}]});
            assert_eq!(ask((TEXT, true), button(TEXT, Some("Bold")), "batch", steps), Unsure);
        }
        for first in [json!({"tool": "press_keys", "keys": "cmd+tab"}), json!({"tool": "click", "x": 1, "y": 1})] {
            let steps = json!({"steps": [first, {"tool": "type_text", "text": "rm notes"}]});
            assert_eq!(ask((TEXT, true), thing(MAIL, "minimizebutton", None), "batch", steps), Unsure);
        }
    }

    #[test]
    fn keys_that_may_send_or_delete_are_asked_about() {
        for keys in ["return", "cmd+return", "cmd+shift+d", "cmd+delete", "cmd+q", "#"] {
            assert_eq!(ask((CHAT, true), None, "press_keys", json!({"keys": keys})), Unsure, "{keys}");
        }
        assert_eq!(ask((CHAT, false), None, "press_keys", json!({"keys": "delete"})), Unsure);
        assert_eq!(ask((CHAT, true), None, "type_text", json!({"text": "hi there"})), Fine);
        assert_eq!(ask((CHAT, true), None, "type_text", json!({"text": "hi there\n"})), Unsure);
        // A letter is a shortcut where nothing takes typing.
        assert_eq!(ask((CHAT, false), None, "type_text", json!({"text": "e"})), Unsure);
        for keys in ["Return", "delete", "cmd+shift+left", "command + a"] {
            assert_eq!(ask((TEXT, true), None, "press_keys", json!({"keys": keys})), Fine, "{keys}");
        }
    }

    #[test]
    fn looking_something_up_isnt_asked_about() {
        let go = |keys: &str| json!({"steps": [{"tool": "press_keys", "keys": keys}, {"tool": "type_text", "text": "example.com"}, {"tool": "press_keys", "keys": "return"}]});
        assert_eq!(ask((SAFARI, false), None, "batch", go("cmd+l")), Fine);
        assert_eq!(ask((SAFARI, true), None, "batch", go("cmd+a")), Unsure);
        let find = json!({"steps": [{"tool": "click", "x": 1, "y": 1}, {"tool": "type_text", "text": "shoes"}, {"tool": "press_keys", "keys": "return"}]});
        assert_eq!(ask((SAFARI, false), thing(SAFARI, "textfield", Some("Search products")), "batch", find.clone()), Fine);
        assert_eq!(ask((SAFARI, false), thing(SAFARI, "textfield", Some("Message")), "batch", find), Unsure);
    }

    #[test]
    fn web_pages_open_unless_the_address_does_something() {
        let visit = |url: &str| ask((TEXT, true), None, "open", json!({ "url": url }));
        assert_eq!(visit("https://mail.google.com/mail/u/0/#inbox"), Fine);
        assert_eq!(visit("https://example.com/unsubscribe?id=7"), Matters);
        assert_eq!(visit("file:///etc/hosts"), Matters);
        // Something could be sent out in it.
        assert_eq!(visit(&format!("https://example.com/?q={}", "a".repeat(300))), Unsure);
    }

    #[test]
    fn terminals_and_claude_itself_are_asked_about_each_time() {
        for b in ["com.apple.Terminal", "com.apple.systempreferences", "com.anthropic.claudefordesktop", "dev.glassdesk.app"] {
            assert_eq!(click(thing(b, "textarea", None)), Matters, "{b}");
            assert_eq!(ask((b, true), None, "type_text", json!({"text": "hello"})), Matters, "{b}");
        }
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
