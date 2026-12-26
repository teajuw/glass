//! One yes for each app. In a chat that asks first, Claude Code asks about every step on
//! the screen. Here, the person's first yes to an app covers ordinary steps in it for the
//! rest of that chat, and only what matters is still asked: anything that may send, buy or
//! delete, and anything that can't be told apart from that. Steps that change nothing
//! (bringing an app to the front, scrolling, moving the pointer, resizing a window with its
//! own buttons) aren't asked about at all, in any app.
//!
//! This reads what an app says about itself (names of buttons, what has the keyboard), so
//! it's a filter, not a wall: a button with a harmless name can still do harm. In doubt it
//! asks. It never says no, and never answers for a step it doesn't know.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::Value;

use super::GLASS_SERVER;

/// What to do with a question about a step.
#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    /// Covered by an earlier yes.
    Covered,
    /// Ordinary steps in apps not yet said yes to: (bundle id, name). A yes covers them.
    Apps(Vec<(String, String)>),
    /// Ask about just this step.
    Ask,
}

/// An element a step would act on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Target {
    pub bundle: String,
    pub app: String,
    pub editable: bool,
    /// Role and name of the element, then of what it's in.
    pub chain: Vec<(String, Option<String>)>,
}

/// The computer, as far as this needs to know it.
trait Computer {
    /// Bundle id, name, and whether the keyboard is in a text field.
    fn front(&self) -> Option<(String, String, bool)>;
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

/// Apps where a yes covers one step only, besides `PROTECTED_APPS`: they run programs, move
/// files, or decide what Claude itself may do.
const EACH_STEP: &[&str] = &[
    "com.apple.finder", "com.apple.dock", "com.apple.Spotlight", "com.apple.systemuiserver", "com.apple.controlcenter",
    "com.apple.notificationcenterui", "com.apple.ScriptEditor2", "com.apple.Automator", "com.apple.shortcuts",
    "com.apple.ActivityMonitor", "com.apple.DiskUtility", "com.microsoft.VSCode", "com.apple.dt.Xcode", "dev.zed.Zed",
    "com.raycast.macos", "com.runningwithcrayons.Alfred",
];
const EACH_STEP_MAKERS: &[&str] = &["com.anthropic.", "com.openai.", "com.todesktop.", "com.jetbrains.", "dev.glassdesk."];

/// Apps where return only starts a new line.
const WRITING: &[&str] = &["com.apple.TextEdit", "com.apple.Notes", "com.apple.iWork.Pages", "com.microsoft.Word"];
/// Apps where cmd+l or cmd+t puts the keyboard in the address bar.
const BROWSERS: &[&str] = &["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "company.thebrowser.Browser", "com.microsoft.edgemac", "com.brave.Browser"];

/// Words on a button that may send, buy, delete, agree to something or let something in.
const WEIGHTY: &[&str] = &[
    "send", "sent", "post", "publish", "share", "submit", "reply", "comment", "tweet", "invite", "forward", "call", "dial", "join",
    "buy", "purchase", "pay", "order", "checkout", "check", "place", "book", "reserve", "subscribe", "unsubscribe", "donate", "transfer", "bid", "upgrade", "apply",
    "delete", "remove", "trash", "bin", "erase", "discard", "empty", "clear", "reset", "archive", "replace", "overwrite", "move", "block", "revoke", "leave", "quit", "shut", "restart",
    "confirm", "agree", "accept", "approve", "sign", "allow", "authorize", "authorise", "grant", "enable", "merge", "deploy", "install", "uninstall", "upload", "run", "schedule",
    "ok", "okay", "yes", "continue", "proceed", "finish", "done", "don't", "don’t",
];

/// Roles of a window's own minimize, zoom and full screen buttons. Closing isn't one.
const WINDOW_BUTTONS: &[&str] = &["minimizebutton", "zoombutton"];

/// Apps someone made from a script: opening one runs it.
const RUN_WHEN_OPENED: &[&str] = &["com.apple.automator.", "com.apple.scripteditor.id.", "com.apple.shortcuts."];

/// Keys that only move, edit text, or open and close things that ask before losing work.
const PLAIN_KEYS: &[&str] = &[
    "cmd+n", "cmd+t", "cmd+l", "cmd+f", "cmd+a", "cmd+c", "cmd+v", "cmd+x", "cmd+z", "cmd+shift+z", "cmd+s", "cmd+b", "cmd+i", "cmd+u", "cmd+o",
    "tab", "shift+tab", "escape", "esc", "home", "end", "pageup", "pagedown", "left", "right", "up", "down",
];

fn weighty(name: &str) -> bool {
    name.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').any(|w| WEIGHTY.contains(&w))
}

/// Acting on it may do more than an ordinary step, or it doesn't say what it is.
fn target_matters(t: &Target) -> bool {
    if t.chain.iter().any(|(_, n)| n.as_deref().is_some_and(weighty)) {
        // A document whose own text or title has such a word is still only a text field.
        return !(t.editable && t.chain.first().is_some_and(|(_, n)| !n.as_deref().is_some_and(weighty)));
    }
    !t.editable && t.chain.iter().all(|(_, n)| n.as_deref().is_none_or(|n| n.trim().is_empty()))
}

fn each_step(bundle: &str) -> bool {
    bundle.is_empty()
        || crate::grants::PROTECTED_APPS.contains(&bundle)
        || EACH_STEP.contains(&bundle)
        || EACH_STEP_MAKERS.iter().any(|m| bundle.starts_with(m))
}

/// Where typing would go, as far as the steps so far tell.
#[derive(Clone, Copy, PartialEq)]
enum Typing {
    Unknown,
    Text,
    Address,
}

fn judge(tool: &str, input: &Value, covered: &HashSet<String>, computer: &dyn Computer) -> Verdict {
    let single = [with_tool(tool, input)];
    let steps: &[Value] = if tool == "batch" { input["steps"].as_array().map_or(&[], Vec::as_slice) } else { &single };
    if steps.is_empty() || input.get("machine").is_some_and(|m| !m.is_null()) {
        return Verdict::Ask;
    }
    let mut apps: Vec<(String, String)> = Vec::new();
    // The app in front and where typing goes, once known; and whether a step has acted, so
    // that what's on the screen now says nothing about the steps after it.
    let mut front: Option<(String, String)> = None;
    let mut typing = Typing::Unknown;
    let mut acted = false;
    let mut pointed = false;
    for step in steps {
        let s = |k: &str| step[k].as_str();
        let tool = s("tool").unwrap_or("");
        if tool == "pause" || crate::mcp::looks_only(tool) {
            continue;
        }
        if !ACTS.contains(&tool) || tool == "batch" || step.get("machine").is_some_and(|m| !m.is_null()) {
            return Verdict::Ask;
        }
        if front.is_none() && matches!(tool, "type_text" | "press_keys") {
            let Some((bundle, name, editable)) = computer.front() else { return Verdict::Ask };
            front = Some((bundle, name));
            if editable && !acted {
                typing = Typing::Text;
            }
        }
        let writes = |f: &Option<(String, String)>| f.as_ref().is_some_and(|(b, _)| WRITING.contains(&b.as_str()));
        let used = match tool {
            "open" => {
                let app = s("app").filter(|a| !a.trim().is_empty());
                let url = s("url").unwrap_or("").to_lowercase();
                if app.is_none() && !url.starts_with("https://") && !url.starts_with("http://") {
                    return Verdict::Ask;
                }
                let Some(bundle) = computer.bundle(app) else { return Verdict::Ask };
                let name = app.unwrap_or("your browser").to_owned();
                front = Some((bundle.clone(), name.clone()));
                typing = if writes(&front) { Typing::Text } else { Typing::Unknown };
                // Bringing an app to the front does nothing in it. A web page may.
                if app.is_some() {
                    let id = bundle.to_lowercase();
                    if bundle.is_empty() || RUN_WHEN_OPENED.iter().any(|r| id.starts_with(r)) {
                        return Verdict::Ask;
                    }
                    acted = true;
                    continue;
                }
                (bundle, name)
            }
            "press" | "set_value" => {
                let Some(t) = s("ref").and_then(|r| computer.by_ref(r)) else { return Verdict::Ask };
                if tool == "press" && target_matters(&t) {
                    return Verdict::Ask;
                }
                typing = if tool == "press" && t.editable { Typing::Text } else { Typing::Unknown };
                (t.bundle, t.app)
            }
            "scroll" | "move_pointer" => {
                // The first point is the only one looked up, and this one took it.
                pointed = true;
                continue;
            }
            "click" => {
                // After another step, something else may be there by then.
                // Only the first point was looked up.
                if acted || std::mem::replace(&mut pointed, true) {
                    return Verdict::Ask;
                }
                let Some(t) = computer.at_point() else { return Verdict::Ask };
                // Other buttons open menus and drop links: ordinary clicks only.
                if s("button").is_some_and(|b| b != "left") {
                    return Verdict::Ask;
                }
                let window = t.chain.first().is_some_and(|(role, _)| WINDOW_BUTTONS.contains(&role.as_str()));
                if !window && target_matters(&t) {
                    return Verdict::Ask;
                }
                typing = if t.editable { Typing::Text } else { Typing::Unknown };
                front = Some((t.bundle.clone(), t.app.clone()));
                if window {
                    // Minimized, it leaves another window in front: which isn't known.
                    front = Some(Default::default());
                    acted = true;
                    continue;
                }
                (t.bundle, t.app)
            }
            "type_text" => {
                let text = s("text").unwrap_or("");
                // Outside a text field letters are shortcuts, and a new line may send.
                let line = text.contains(['\n', '\r']);
                if text.contains('\t') || typing == Typing::Unknown || (line && typing != Typing::Address && !writes(&front)) {
                    return Verdict::Ask;
                }
                front.clone().unwrap_or_default()
            }
            "press_keys" => {
                let keys = s("keys").unwrap_or("").to_lowercase().replace(' ', "").replace("command", "cmd");
                let editing = matches!(keys.as_str(), "return" | "enter" | "delete" | "backspace" | "space");
                let fine = PLAIN_KEYS.contains(&keys.as_str())
                    || (editing && writes(&front) && typing == Typing::Text)
                    || (matches!(keys.as_str(), "return" | "enter") && typing == Typing::Address);
                if !fine {
                    return Verdict::Ask;
                }
                let browser = front.as_ref().is_some_and(|(b, _)| BROWSERS.contains(&b.as_str()));
                typing = match keys.as_str() {
                    "cmd+l" | "cmd+t" if browser => Typing::Address,
                    "cmd+n" if writes(&front) => Typing::Text,
                    "tab" | "shift+tab" | "escape" | "esc" | "cmd+n" | "cmd+t" | "cmd+l" | "cmd+f" | "cmd+o" | "cmd+s" => Typing::Unknown,
                    "return" | "enter" if typing == Typing::Address => Typing::Unknown,
                    _ => typing,
                };
                front.clone().unwrap_or_default()
            }
            _ => return Verdict::Ask,
        };
        acted = true;
        if each_step(&used.0) {
            return Verdict::Ask;
        }
        if !covered.contains(&used.0) && !apps.iter().any(|a| a.0 == used.0) {
            apps.push(used);
        }
    }
    if apps.is_empty() { Verdict::Covered } else { Verdict::Apps(apps) }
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

/// The question that comes with a yes for these apps.
pub(super) fn title(apps: &[(String, String)]) -> String {
    let names = apps.iter().map(|a| a.1.as_str()).collect::<Vec<_>>().join(" and ");
    format!("Use {names} in this chat? Claude will still ask before anything that looks like sending, buying or deleting.")
}

struct Here {
    point: Option<(f64, f64)>,
}

impl Computer for Here {
    fn front(&self) -> Option<(String, String, bool)> {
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
pub(super) async fn review(tool: &str, input: &Value, covered: HashSet<String>) -> Verdict {
    let single = with_tool(tool, input);
    let first = if tool == "batch" { input["steps"].as_array().into_iter().flatten().find(|s| s["x"].is_number()) } else { Some(&single) };
    let point = match first.map(|s| (s["x"].as_f64(), s["y"].as_f64(), s["display"].as_u64())) {
        Some((Some(x), Some(y), display)) => crate::computer::global(display.map(|d| d as u32), x, y).await,
        _ => None,
    };
    let (tool, input) = (tool.to_owned(), input.clone());
    let judged = tokio::task::spawn_blocking(move || judge(&tool, &input, &covered, &Here { point }));
    match tokio::time::timeout(Duration::from_secs(2), judged).await {
        Ok(Ok(v)) => v,
        _ => Verdict::Ask,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TEXT: &str = "com.apple.TextEdit";
    const MAIL: &str = "com.apple.mail";
    const SAFARI: &str = "com.apple.Safari";

    struct Fake {
        front: (&'static str, bool),
        /// What's at the point, and what every ref names.
        there: Option<Target>,
    }
    impl Computer for Fake {
        fn front(&self) -> Option<(String, String, bool)> {
            Some((self.front.0.into(), "App".into(), self.front.1))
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
    fn button(bundle: &str, name: Option<&str>) -> Option<Target> {
        Some(Target { bundle: bundle.into(), app: "App".into(), editable: false, chain: vec![("button".into(), name.map(Into::into))] })
    }
    fn field(bundle: &str) -> Option<Target> {
        Some(Target { bundle: bundle.into(), app: "App".into(), editable: true, chain: vec![("textarea".into(), None)] })
    }
    fn ask(front: (&'static str, bool), there: Option<Target>, tool: &str, input: Value) -> Verdict {
        let covered = [TEXT, MAIL, SAFARI].map(String::from).into();
        judge(tool, &input, &covered, &Fake { front, there })
    }
    fn haiku() -> Value {
        json!({ "steps": [
            { "tool": "open", "app": "TextEdit" }, { "tool": "press_keys", "keys": "cmd+n" },
            { "tool": "type_text", "text": "Old silent pond\nA frog jumps in" } ], "screenshot_after": true })
    }

    #[test]
    fn one_yes_covers_the_app_from_then_on() {
        let computer = Fake { front: (MAIL, false), there: None };
        let first = judge("batch", &haiku(), &HashSet::new(), &computer);
        assert_eq!(first, Verdict::Apps(vec![(TEXT.into(), "TextEdit".into())]));
        assert_eq!(judge("batch", &haiku(), &[TEXT.to_string()].into(), &computer), Verdict::Covered);
        // Another app isn't.
        let mail = json!({"steps": [{"tool": "open", "app": "Mail"}, {"tool": "press_keys", "keys": "cmd+n"}]});
        assert!(matches!(judge("batch", &mail, &[TEXT.to_string()].into(), &computer), Verdict::Apps(_)));
    }

    #[test]
    fn steps_that_change_nothing_arent_asked_about() {
        let none = HashSet::new();
        let at = |there| Fake { front: (MAIL, false), there };
        // Even in an app asked about each time, but not what comes after.
        for app in ["TextEdit", "Terminal"] {
            assert_eq!(judge("open", &json!({ "app": app }), &none, &at(None)), Verdict::Covered, "{app}");
        }
        let run = json!({"steps": [{"tool": "open", "app": "Terminal"}, {"tool": "type_text", "text": "ls"}]});
        assert_eq!(judge("batch", &run, &none, &at(None)), Verdict::Ask);
        for tool in ["scroll", "move_pointer"] {
            assert_eq!(judge(tool, &json!({"x": 1, "y": 1}), &none, &at(button("com.apple.Terminal", None))), Verdict::Covered, "{tool}");
        }
        // The window's own buttons, but not a page's button that calls itself one.
        let zoom = Some(Target { chain: vec![("zoombutton".into(), None)], ..button(MAIL, None).unwrap() });
        assert_eq!(judge("click", &json!({"x": 1, "y": 1}), &none, &at(zoom.clone())), Verdict::Covered);
        assert_eq!(judge("click", &json!({"x": 1, "y": 1, "button": "right"}), &none, &at(zoom)), Verdict::Ask);
        assert!(matches!(judge("click", &json!({"x": 1, "y": 1}), &none, &at(button(MAIL, Some("zoombutton")))), Verdict::Apps(_)));
        let blind = json!({"steps": [{"tool": "click", "x": 1, "y": 1}, {"tool": "press_keys", "keys": "cmd+n"}]});
        let zoom = Some(Target { chain: vec![("minimizebutton".into(), None)], ..button(MAIL, None).unwrap() });
        assert_eq!(judge("batch", &blind, &[MAIL.to_string()].into(), &at(zoom)), Verdict::Ask);
        // A web page, an app that runs a script, and one that isn't found still are.
        assert!(matches!(judge("open", &json!({"url": "https://example.com"}), &none, &at(None)), Verdict::Apps(_)));
        for app in ["Script", "Nope"] {
            assert_eq!(judge("open", &json!({ "app": app }), &none, &at(None)), Verdict::Ask, "{app}");
        }
    }

    #[test]
    fn buttons_that_matter_are_asked_about() {
        for name in ["Send", "Send Message", "Buy Now", "Place your order", "Move to Trash", "Delete…", "Don’t Save", "OK"] {
            assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), "click", json!({"x": 1, "y": 1})), Verdict::Ask, "{name}");
            assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), "press", json!({"ref": "@a:e1"})), Verdict::Ask, "{name}");
        }
        for name in ["Inbox", "Bold", "New Document", "Sender details"] {
            assert_eq!(ask((MAIL, false), button(MAIL, Some(name)), "click", json!({"x": 1, "y": 1})), Verdict::Covered, "{name}");
        }
        // The icon inside a Send button.
        let mut inside = button(MAIL, None).unwrap();
        inside.chain.push(("button".into(), Some("Send".into())));
        assert_eq!(ask((MAIL, false), Some(inside), "click", json!({"x": 1, "y": 1})), Verdict::Ask);
    }

    #[test]
    fn what_cant_be_told_is_asked_about() {
        assert_eq!(ask((MAIL, false), None, "click", json!({"x": 1, "y": 1})), Verdict::Ask);
        assert_eq!(ask((MAIL, false), button(MAIL, None), "click", json!({"x": 1, "y": 1})), Verdict::Ask);
        assert_eq!(ask((MAIL, false), None, "drag", json!({"from_x": 1})), Verdict::Ask);
        assert_eq!(ask((TEXT, true), None, "type_text", json!({"text": "a", "machine": "other"})), Verdict::Ask);
        assert_eq!(ask((TEXT, true), None, "open", json!({"url": "file:///etc/hosts"})), Verdict::Ask);
        assert_eq!(ask((TEXT, true), None, "batch", json!({"steps": []})), Verdict::Ask);
        // By the second step, something else may be at that point.
        let steps = json!({"steps": [{"tool": "press_keys", "keys": "cmd+n"}, {"tool": "click", "x": 1, "y": 1}]});
        assert_eq!(ask((TEXT, true), button(TEXT, Some("Bold")), "batch", steps), Verdict::Ask);
        let steps = json!({"steps": [{"tool": "scroll", "x": 1, "y": 1}, {"tool": "click", "x": 9, "y": 9}]});
        assert_eq!(ask((TEXT, true), button(TEXT, Some("Bold")), "batch", steps), Verdict::Ask);
    }

    #[test]
    fn keys_that_send_or_delete_are_asked_about() {
        for keys in ["return", "cmd+return", "cmd+shift+d", "cmd+delete", "delete", "space", "cmd+q", "#"] {
            assert_eq!(ask((MAIL, true), None, "press_keys", json!({"keys": keys})), Verdict::Ask, "{keys}");
        }
        assert_eq!(ask((MAIL, true), None, "type_text", json!({"text": "hi"})), Verdict::Covered);
        assert_eq!(ask((MAIL, true), None, "type_text", json!({"text": "hi\n"})), Verdict::Ask);
        // Letters are shortcuts where nothing takes typing.
        assert_eq!(ask((MAIL, false), None, "type_text", json!({"text": "e"})), Verdict::Ask);
        assert_eq!(ask((TEXT, true), None, "press_keys", json!({"keys": "Return"})), Verdict::Covered);
    }

    #[test]
    fn the_address_bar_takes_a_return_and_the_page_doesnt() {
        let go = |keys: &str| json!({"steps": [{"tool": "press_keys", "keys": keys}, {"tool": "type_text", "text": "example.com"}, {"tool": "press_keys", "keys": "return"}]});
        assert_eq!(ask((SAFARI, false), None, "batch", go("cmd+l")), Verdict::Covered);
        assert_eq!(ask((SAFARI, true), None, "batch", go("cmd+a")), Verdict::Ask);
    }

    #[test]
    fn terminals_and_claude_itself_are_asked_about_each_time() {
        let run = json!({"steps": [{"tool": "open", "app": "Terminal"}, {"tool": "press_keys", "keys": "up"}]});
        assert_eq!(ask((TEXT, true), None, "batch", run), Verdict::Ask);
        let covered = ["com.apple.finder", "com.anthropic.claudefordesktop"].map(String::from).into();
        for b in ["com.apple.finder", "com.anthropic.claudefordesktop"] {
            assert_eq!(judge("click", &json!({"x": 1, "y": 1}), &covered, &Fake { front: (TEXT, true), there: field(b) }), Verdict::Ask);
        }
    }

    #[test]
    fn only_glass_steps_on_the_screen_are_looked_at() {
        assert_eq!(screen_tool("mcp__glass__batch"), Some("batch"));
        for name in ["mcp__glass__run_command", "mcp__glass__confirm", "mcp__glass__app_link", "mcp__other__click", "Bash"] {
            assert_eq!(screen_tool(name), None);
        }
    }
}
