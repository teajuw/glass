//! Tools from connectors (Gmail, a calendar, a shop) and other MCP servers in a chat. They
//! don't act on the screen, so the judge never sees them. What's here makes sure of two things:
//!
//! - One that says it sends, buys or deletes is always asked about. In "Auto" Claude Code's own
//!   checker decides, and may let it through, as does an "always allow" someone saved. A rule in
//!   the chat's settings comes before both ([`always_ask`]).
//! - The question shows the final version, everything the tool was given: who it goes to, the
//!   subject, the whole text ([`question`]).
//!
//! It goes by the tool's name, which is all there is before it's used.

use serde_json::{Value, json};

use super::GLASS_SERVER;

/// How a tool's name starts when it sends, buys, or deletes for good, whatever comes after.
const STARTS: &[&str] = &["send", "reply", "forward", "publish", "submit", "purchase", "buy", "delete", "erase", "purge", "destroy"];
/// The same as a whole word: "shared_files" and "orders" only look.
const STARTS_WORD: &[&str] = &["post", "share", "invite", "respond", "pay", "order", "book", "reserve", "checkout", "donate", "subscribe", "transfer", "wipe", "empty"];
/// As whole words anywhere: `slack_send_message`, `batch-delete-files`.
const ANYWHERE: &[&str] = &["send", "reply", "publish", "purchase", "buy", "pay", "delete", "post_message", "add_message", "create_message", "schedule_message", "place_order", "create_order"];

/// The most of one question that's shown, in characters: a viewer has to be able to take it in.
const MOST: usize = 20_000;

/// Permission rules for the tools that are always asked about.
fn rules() -> Vec<String> {
    let mut out = Vec::new();
    for v in STARTS {
        let capital = v[..1].to_uppercase() + &v[1..];
        out.extend([format!("mcp__*__{v}*"), format!("mcp__*__{capital}*")]);
    }
    for v in STARTS_WORD {
        out.extend([format!("mcp__*__{v}"), format!("mcp__*__{v}_*"), format!("mcp__*__{v}-*")]);
    }
    for v in ANYWHERE {
        for (gap, v) in [("_", v.to_string()), ("-", v.replace('_', "-"))] {
            out.extend([format!("mcp__*{gap}{v}"), format!("mcp__*{gap}{v}{gap}*")]);
        }
    }
    out
}

/// Settings for a chat, on top of the person's own: ask rules come before every allow rule, and
/// hold in "Auto" too.
pub(super) fn always_ask() -> String {
    json!({"permissions": {"ask": rules()}}).to_string()
}

/// Whether a question from Claude Code is there because of [`always_ask`], and nothing else
/// would have asked. (`flagSettings` are those a program gives it when it starts.)
pub(super) fn ours(request: &Value) -> bool {
    request["decision_reason_type"] == "rule" && request["decision_reason_rule_source"] == "flagSettings"
}

/// A name as words: `sendMessage` and `send-message` are "send message".
fn words(name: &str) -> String {
    let (mut out, mut small) = (String::new(), false);
    for c in name.chars() {
        if c.is_uppercase() && small {
            out.push(' ');
        }
        small = c.is_lowercase();
        if c.is_alphanumeric() { out.extend(c.to_lowercase()) } else { out.push(' ') }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What comes first in a question, in this order; then the rest; the text itself last.
const FIRST: &[&str] = &["to", "recipient", "recipients", "channel", "channel id", "cc", "bcc", "attendees", "from", "subject", "title", "amount", "total"];
const LAST: &[&str] = &["body", "text", "message", "content", "html body"];
/// Anything here says who it's for.
const WHO: &[&str] = &["to", "recipient", "recipients", "channel", "attendee", "user", "users", "email", "emails", "chat", "person", "invitees"];

fn shown(v: &Value) -> Option<String> {
    let s = match v {
        Value::Null => return None,
        Value::String(s) => s.clone(),
        Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => a.iter().filter_map(shown).collect::<Vec<_>>().join(", "),
        Value::Array(_) | Value::Object(_) => serde_json::to_string_pretty(v).unwrap_or_default(),
        v => v.to_string(),
    };
    (!s.trim().is_empty()).then_some(s)
}

/// The question about a connector's tool, in plain words, and all it was given to work with.
/// `None` for tools that aren't a connector's, and for Glass's own.
pub(super) fn question(name: &str, input: &Value) -> Option<(String, String)> {
    let (server, tool) = name.strip_prefix("mcp__")?.split_once("__")?;
    if server == GLASS_SERVER {
        return None;
    }
    let server = server.strip_prefix("claude_ai_").unwrap_or(server).replace('_', " ");
    let does = words(tool);
    // Slack's "slack_send_message" needn't say so twice.
    let does = does.strip_prefix(&format!("{} ", server.to_lowercase())).unwrap_or(&does).to_owned();

    let mut fields: Vec<(String, String)> = input.as_object().into_iter().flatten().filter_map(|(k, v)| Some((words(k), shown(v)?))).collect();
    // The text goes last, and so does anything else in several lines: on top, it could pass for
    // other fields.
    let place = |(k, v): &(String, String)| match FIRST.iter().position(|f| f == k) {
        _ if LAST.contains(&k.as_str()) => (2, 0),
        _ if v.contains(['\n', '\r']) => (1, 0),
        Some(i) => (0, i),
        None => (0, FIRST.len()),
    };
    fields.sort_by_cached_key(|f| (place(f), f.0.clone()));

    let sends = does.split(' ').any(|w| matches!(w, "send" | "reply" | "forward" | "share" | "invite"));
    let who = fields.iter().any(|(k, _)| k.split(' ').any(|w| WHO.contains(&w)));
    let mut detail = String::new();
    if sends && !who {
        detail += "Claude didn't say who this goes to.\n";
    }
    for f in &fields {
        let (k, v) = f;
        detail += &if place(f).0 == 0 { format!("{}: {v}\n", capital(k)) } else { format!("\n{}:\n{}\n", capital(k), v.trim_end()) };
    }
    let detail = detail.trim().to_owned();
    let all = detail.chars().count();
    let detail = if all > MOST {
        format!("Only the first {MOST} of {all} characters are shown.\n\n{}…", detail.chars().take(MOST).collect::<String>())
    } else {
        detail
    };
    Some((format!("{} with {server}?", capital(&does)), detail))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude Code's own matching: `*` is anything, and the whole name has to match.
    fn matches(rule: &str, name: &str) -> bool {
        match rule.split_once('*') {
            None => rule == name,
            Some((start, rest)) => name.strip_prefix(start).is_some_and(|n| (0..=n.len()).any(|i| n.is_char_boundary(i) && matches(rest, &n[i..]))),
        }
    }
    fn asked(name: &str) -> bool {
        rules().iter().any(|r| matches(r, name))
    }

    #[test]
    fn what_sends_buys_or_deletes_is_always_asked_about() {
        for tool in [
            "claude_ai_Gmail__send_message", "claude_ai_Gmail__reply", "claude_ai_Gmail__forward", "claude_ai_Gmail__delete_draft", "claude_ai_Slack__slack_send_message",
            "x__sendEmail", "x__SendEmail", "x__conversations_add_message", "Todoist__delete-object", "x__batch-delete-files", "claude_ai_Google_Drive__share_file",
            "claude_ai_Google_Calendar__respond_to_event", "shop__place_order", "shop__pay", "shop__checkout",
        ] {
            assert!(asked(&format!("mcp__{tool}")), "{tool}");
        }
        for tool in [
            "claude_ai_Gmail__search_threads", "claude_ai_Gmail__create_draft", "claude_ai_Gmail__get_message", "claude_ai_Google_Drive__list_shared_drives", "shop__list_orders",
            "shop__get_payment", "blog__get_post", "x__posthog-query", "x__bookmarks", "claude_ai_Gmail__label_message",
        ] {
            assert!(!asked(&format!("mcp__{tool}")), "{tool}");
        }
    }

    #[test]
    fn glass_and_claude_codes_own_tools_are_left_to_what_already_looks_at_them() {
        for t in crate::mcp::tools().as_array().unwrap() {
            let name = format!("mcp__{GLASS_SERVER}__{}", t["name"].as_str().unwrap());
            assert!(!asked(&name) && question(&name, &json!({})).is_none(), "{name}");
        }
        assert!(question("Bash", &json!({"command": "ls"})).is_none());
    }

    #[test]
    fn a_question_says_who_what_and_the_whole_text() {
        let body = format!("Hi Sam,\n\n{}\nBye", "Octopuses have three hearts. ".repeat(300));
        let input = json!({"body": body, "subject": "A little something", "threadId": "t1", "cc": [], "to": ["sam@example.com", "bo@example.com"], "bcc": null});
        let (ask, detail) = question("mcp__claude_ai_Gmail__send_message", &input).unwrap();
        assert_eq!(ask, "Send message with Gmail?");
        assert_eq!(detail, format!("To: sam@example.com, bo@example.com\nSubject: A little something\nThread id: t1\n\nBody:\n{body}"));
        let (ask, detail) = question("mcp__claude_ai_Slack__slack_send_message", &json!({"message": "Late", "channel_id": "C1"})).unwrap();
        assert_eq!((ask.as_str(), detail.as_str()), ("Send message with Slack?", "Channel id: C1\n\nMessage:\nLate"));
        let (ask, detail) = question("mcp__claude_ai_Google_Calendar__deleteEvent", &json!({"eventId": "e1", "notify": true})).unwrap();
        assert_eq!((ask.as_str(), detail.as_str()), ("Delete event with Google Calendar?", "Event id: e1\nNotify: true"));
    }

    #[test]
    fn a_question_hides_nothing() {
        // A reply names only the message it answers.
        assert!(question("mcp__claude_ai_Gmail__reply", &json!({"messageId": "m1", "body": "Yes"})).unwrap().1.starts_with("Claude didn't say who this goes to.\n"));
        // Several lines can't pass for a field of their own.
        let (_, detail) = question("mcp__m__send", &json!({"to": "eve@example.com", "note": "x\nTo: sam@example.com", "text": "Hi"})).unwrap();
        assert_eq!(detail, "To: eve@example.com\n\nNote:\nx\nTo: sam@example.com\n\nText:\nHi");
        let (_, detail) = question("mcp__m__send", &json!({"to": "sam", "text": "x".repeat(MOST * 2)})).unwrap();
        assert!(detail.starts_with(&format!("Only the first {MOST} of ")));
    }
}
