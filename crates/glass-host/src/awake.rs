//! Keeping this computer's screen on for one job, for as long as its owner said yes to.
//! macOS locks an idle Mac when its screen sleeps, and no agent can unlock it.
//!
//! The yes is Glass's usual question, so it's given in Glass and not by the agent. The time
//! ends by itself, on Stop, and when Glass restarts; the Mac's own settings aren't touched.

use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};

pub const SHORTEST: u32 = 5;
pub const LONGEST: u32 = 240;
/// How long the question stays up.
const ASK_FOR: Duration = Duration::from_secs(1800);
/// After a no, the same thing isn't asked again this soon (seconds).
const NO_LASTS: u64 = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Held {
    /// On until then (Unix time).
    until: u64,
    /// A question is up.
    asked: bool,
    /// When the owner last said no.
    no: u64,
}

static HELD: Mutex<Held> = Mutex::new(Held { until: 0, asked: false, no: 0 });

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Until when the screen is kept on (Unix time). Stop ends it for good.
pub fn until() -> Option<u64> {
    let mut held = HELD.lock().unwrap();
    if held.until != 0 && (held.until <= now() || crate::computer::status().stopped) {
        held.until = 0;
    }
    (held.until != 0).then_some(held.until)
}

/// What to do with a request for `minutes`.
#[derive(Debug, PartialEq)]
enum Next {
    /// It's on for that long already.
    On(u64),
    Waiting,
    Refused,
    Ask,
}

fn next(held: Held, minutes: u32, now: u64) -> Next {
    // A minute's slack: asking twice for the same hour isn't asking for more.
    if held.until + 60 >= now + minutes as u64 * 60 {
        Next::On(held.until)
    } else if held.asked {
        Next::Waiting
    } else if now.saturating_sub(held.no) < NO_LASTS {
        Next::Refused
    } else {
        Next::Ask
    }
}

/// An agent asks for `minutes` for `why`. Answers at once with how it stands; asked again
/// later, it says what the owner answered.
pub fn request(minutes: u32, why: &str) -> Result<Value, String> {
    if crate::computer::status().stopped {
        return Err("The user stopped the agent.".into());
    }
    if crate::unlock::locked() {
        return Err("The screen is locked already, and only the person can unlock it.".into());
    }
    until();
    let minutes = minutes.clamp(SHORTEST, LONGEST);
    let why: String = why.trim().chars().take(200).collect();
    let mut held = HELD.lock().unwrap();
    Ok(match next(*held, minutes, now()) {
        Next::On(until) => json!({ "awake": "on", "until": until }),
        Next::Waiting => json!({ "awake": "waiting" }),
        Next::Refused => json!({ "awake": "no" }),
        Next::Ask => {
            held.asked = true;
            tokio::spawn(async move {
                let text = format!("Keep this computer's screen on for {minutes} minutes, so it doesn't lock?{}", if why.is_empty() { String::new() } else { format!(" For: {why}") });
                let answer = crate::computer::ask_owner("confirm", &text, None, ASK_FOR).await;
                let mut held = HELD.lock().unwrap();
                held.asked = false;
                match answer {
                    Some(a) if a.ok => held.until = held.until.max(now() + minutes as u64 * 60),
                    Some(_) => held.no = now(),
                    None => {}
                }
            });
            json!({ "awake": "asked", "minutes": minutes })
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_and_takes_no_for_an_answer() {
        let t = 1_000_000;
        let none = Held::default();
        assert_eq!(next(none, 60, t), Next::Ask);
        assert_eq!(next(Held { asked: true, ..none }, 60, t), Next::Waiting);
        assert_eq!(next(Held { no: t - 10, ..none }, 60, t), Next::Refused);
        assert_eq!(next(Held { no: t - NO_LASTS, ..none }, 60, t), Next::Ask);
    }

    #[test]
    fn more_time_needs_another_yes() {
        let t = 1_000_000;
        let on = Held { until: t + 3600, ..Held::default() };
        assert_eq!(next(on, 60, t), Next::On(t + 3600));
        assert_eq!(next(on, 60, t + 30), Next::On(t + 3600));
        assert_eq!(next(on, 120, t), Next::Ask);
    }
}
