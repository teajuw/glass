//! The border with Swift. `include/glass.h` declares the same functions and says how to use
//! them; change both together.
//!
//! Talking to Claude, not using the computer: there's no way here to send a click or a key.

use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::Duration;

use objc2_core_foundation::CFRetained;
use serde_json::{Value, json};
use tokio::runtime::Runtime;

use crate::device;
use crate::viewer::sys::Picture;
use crate::viewer::{Session, Status, Target};

/// What the app may say to the computer: to Claude, what steers it, and which display to show.
const SAYS: &[&str] = &["chats", "agent", "agentAnswer", "selectDisplay"];
/// What the app hears of what the computer says. `welcome` starts every connection.
const HEARS: &[&str] = &["welcome", "chats", "agentStatus", "agentAction", "agentAsk", "agentAnswered", "error"];

pub struct GlassSession {
    session: Session,
    /// The picture given last. Kept, so its buffer can't come back as a different picture.
    given: Option<Picture>,
}

fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("glass").enable_all().build().expect("threads"))
}

/// # Safety
/// `s` is null or a C string.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() }
}

fn give(s: String) -> *mut c_char {
    CString::new(s.replace('\0', "")).unwrap_or_default().into_raw()
}

/// # Safety
/// `dir` and `name` are C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_start(dir: *const c_char, name: *const c_char, hz: f64) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let device = unsafe { device::Device { dir: text(dir).into(), name: text(name), hz } };
    ONCE.call_once(|| {
        let _ = tracing::subscriber::set_global_default(tracing_subscriber::fmt().with_max_level(tracing::Level::INFO).with_ansi(false).with_writer(std::io::stderr).finish());
        let _ = rustls::crypto::ring::default_provider().install_default();
        device::set(device);
    });
}

/// # Safety
/// `address` is a C string; `error` and `again` are null or somewhere to put one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_open(address: *const c_char, error: *mut *mut c_char, again: *mut bool) -> *mut GlassSession {
    let address = unsafe { text(address) };
    // What's wrong with the address itself stays wrong; a computer that can't be found may turn up.
    let (target, passing) = match Target::from_url(&address) {
        None => (Err(anyhow::anyhow!("That doesn't look like an address.")), false),
        Some(t) if t.remote.is_some() => (Err(anyhow::anyhow!("This app can't open links from anywhere yet. Use the computer's Tailscale or Wi-Fi address.")), false),
        Some(t) => (t.settle(), true),
    };
    if !again.is_null() {
        unsafe { *again = passing };
    }
    match target {
        Ok(target) => {
            let session = Session::start(runtime().handle(), target);
            // No sound in this app.
            session.viewer.audio_on.store(false, Ordering::Relaxed);
            Box::into_raw(Box::new(GlassSession { session, given: None }))
        }
        Err(e) => {
            if !error.is_null() {
                unsafe { *error = give(format!("{e:#}")) };
            }
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// `s` came from `glass_open` and isn't used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_close(s: *mut GlassSession) {
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
}

/// # Safety
/// `s` is an open session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_wait(s: *mut GlassSession, ms: u32) {
    let viewer = unsafe { &*s }.session.viewer.clone();
    let _ = runtime().block_on(async { tokio::time::timeout(Duration::from_millis(ms.into()), viewer.changed()).await });
}

/// # Safety
/// `s` is an open session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_picture(s: *mut GlassSession) -> *mut c_void {
    let s = unsafe { &mut *s };
    let Some(new) = s.session.viewer.picture(0) else { return std::ptr::null_mut() };
    if s.given.as_ref().is_some_and(|old| CFRetained::as_ptr(&old.0) == CFRetained::as_ptr(&new.0)) {
        return std::ptr::null_mut();
    }
    s.given = Some(new.clone());
    CFRetained::into_raw(new.0).as_ptr().cast()
}

/// # Safety
/// `s` is an open session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_viewport(s: *mut GlassSession, width: u32, height: u32) {
    unsafe { &*s }.session.viewport(&[[width, height]]);
}

/// # Safety
/// `s` is an open session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_status(s: *mut GlassSession) -> *mut c_char {
    let viewer = &unsafe { &*s }.session.viewer;
    let (state, msg) = match viewer.status() {
        Status::Connecting(m) => ("connecting", m),
        Status::Live => ("live", String::new()),
        Status::Refused(m) => ("refused", m),
    };
    let live = viewer.live.lock().unwrap().clone();
    give(
        json!({
            "state": state,
            "msg": msg,
            "width": live.width,
            "height": live.height,
            "codec": live.codec,
            "display": viewer.streams().first().map(|s| s.display),
            "displays": viewer.displays(),
            "fps": live.fps,
            "ms": live.latency_ms,
            "rtt": live.rtt_ms,
            "decoded": live.decoded,
            "dropped": live.dropped,
        })
        .to_string(),
    )
}

/// # Safety
/// `s` is an open session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_messages(s: *mut GlassSession) -> *mut c_char {
    let heard: Vec<Value> = unsafe { &*s }.session.viewer.take_inbox().into_iter().filter(|m| m["t"].as_str().is_some_and(|t| HEARS.contains(&t))).collect();
    if heard.is_empty() { std::ptr::null_mut() } else { give(Value::from(heard).to_string()) }
}

/// # Safety
/// `s` is an open session, `message` a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_send(s: *mut GlassSession, message: *const c_char) -> bool {
    let Ok(message) = serde_json::from_str::<Value>(&unsafe { text(message) }) else { return false };
    let known = message["t"].as_str().is_some_and(|t| SAYS.contains(&t));
    if known {
        unsafe { &*s }.session.control(message);
    }
    known
}

/// # Safety
/// `s` is null or a string this library gave, not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn glass_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}
