//! The iPhone app's native half: the Glass app's own viewer (`crates/glass-host/src/viewer`,
//! compiled from there, as `crates/glass-android` does) with the Mac's VideoToolbox decoder,
//! behind a small C interface (`c_api`, `include/glass.h`) for the Swift app in `ios/`.
#![cfg(target_os = "ios")]

mod c_api;
mod device;

// Shared with the host, from its own files. They reach each other as `crate::…`; the few
// other things they ask of the host are below.
#[path = "../../glass-host/src/viewer/mod.rs"]
#[allow(dead_code, unused_imports, unused_assignments, unused_mut, unused_variables)]
mod viewer;
#[path = "../../glass-host/src/wire.rs"]
#[allow(dead_code)]
mod wire;

pub(crate) use device::config_dir;

/// Only a host has its own token.
pub(crate) fn default_token_file() -> std::path::PathBuf {
    config_dir().join("token")
}

mod remote {
    pub use crate::wire::{b64url, b64url_decode, direct_payload, verify};
}

mod control {
    pub use crate::wire::{STREAM_CLIPBOARD, STREAM_FILE, STREAM_INPUT, STREAM_LOSSLESS};

    pub fn getrandom(buf: &mut [u8]) -> anyhow::Result<()> {
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), buf).map_err(|_| anyhow::anyhow!("random"))
    }
}

mod actions {
    pub use crate::wire::grant_hash;
}

mod nearby {
    pub use crate::wire::private;
}

mod clip {
    pub const MAX_IMAGE: usize = 8 << 20;
}

mod support {
    pub use crate::device::computer_name;
}
