//! How the person answered each question, kept on this computer to learn from later: one
//! JSON object a line in `answers.jsonl`, next to the token, readable only by its owner.

use std::io::Write;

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
    let path = crate::config_dir().join("answers.jsonl");
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(crate::config_dir())?;
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MOST) {
            std::fs::rename(&path, path.with_file_name("answers.old.jsonl"))?;
        }
        let mut open = std::fs::OpenOptions::new();
        open.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
        writeln!(open.open(&path)?, "{line}")
    };
    // Tests answer questions too.
    if cfg!(test) {
        return;
    }
    if let Err(e) = write() {
        tracing::warn!("chats: an answer wasn't kept: {e}");
    }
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
}
