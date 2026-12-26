//! What the shared viewer asks of the phone it's on, as the Swift app told it at startup.

use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Device {
    /// The app's private folder.
    pub dir: PathBuf,
    /// What the person calls this phone.
    pub name: String,
    /// The screen's fastest refresh rate.
    pub hz: f64,
}

static DEVICE: OnceLock<Device> = OnceLock::new();

pub fn set(device: Device) {
    let _ = DEVICE.set(device);
}

pub fn screen_hz() -> Option<f64> {
    DEVICE.get().map(|d| d.hz).filter(|&hz| hz > 1.0)
}

pub fn config_dir() -> PathBuf {
    DEVICE.get().map(|d| d.dir.clone()).unwrap_or_default()
}

pub fn computer_name() -> String {
    DEVICE.get().map(|d| d.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "iPhone".into())
}
