//! How the person answered each question, kept on this computer to learn from later: one
//! JSON object a line in `answers.jsonl`, next to the token, readable only by its owner.
//! Off until the person wants it, as it holds what was on their screen: answers are kept
//! while that file exists. An empty one turns it on, removing it turns it off.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

/// Bytes kept; past this the file becomes `answers.old.jsonl`, in place of the one before.
const MOST: u64 = 20 << 20;

/// A question that's up: what's kept of it once it's answered.
pub(super) struct Question {
    pub tool: String,
    /// What was about to happen, and on what screen, as the judge read it.
    pub about: String,
    /// Who sent it to the person: Glass's own rules, the judge, or a judge that didn't answer.
    pub by: &'static str,
}

fn entry(q: &Question, answer: &str, note: Option<&str>) -> Value {
    json!({ "at": super::now_ms(), "tool": q.tool, "about": q.about, "by": q.by, "answer": answer, "note": note })
}

pub(super) fn keep(q: &Question, answer: &str, note: Option<&str>) {
    append(entry(q, answer, note));
}

/// The reason for an answer, when it comes after it.
pub(super) fn keep_why(text: &str) {
    append(json!({ "at": super::now_ms(), "why": text }));
}

fn append(line: Value) {
    if let Err(e) = add(&crate::config_dir().join("answers.jsonl"), &line) {
        tracing::warn!("chats: an answer wasn't kept: {e}");
    }
}

fn add(path: &Path, line: &Value) -> std::io::Result<()> {
    let Ok(now) = std::fs::metadata(path) else { return Ok(()) };
    if now.len() > MOST {
        std::fs::rename(path, path.with_file_name("answers.old.jsonl"))?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    #[cfg(unix)]
    f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    writeln!(f, "{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_says_what_it_was_about() {
        let q = Question { tool: "click".into(), about: "App: Mail\nNext step: Click button \"Send\"".into(), by: "judge" };
        let e = entry(&q, "unclear", Some("what does it do?"));
        assert_eq!((e["answer"].as_str(), e["by"].as_str(), e["note"].as_str()), (Some("unclear"), Some("judge"), Some("what does it do?")));
        assert!(!e.to_string().contains('\n'), "one line");
    }

    #[test]
    fn nothing_is_kept_until_the_file_is_there() {
        let dir = std::env::temp_dir().join(format!("glass-answers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("answers.jsonl");
        add(&path, &json!({"answer": "no"})).unwrap();
        assert!(!path.exists());
        std::fs::write(&path, "").unwrap();
        add(&path, &json!({"answer": "yes"})).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"answer\":\"yes\"}\n");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
