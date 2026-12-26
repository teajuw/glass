//! Stands in for the viewer's `rtc.rs` on an iPhone: no links from anywhere yet, because the
//! WebRTC library's `nix` doesn't compile for iOS. A tailnet or local network doesn't need it.

use anyhow::{Result, bail};
use bytes::Bytes;

/// None can be made, so nothing below it ever runs.
enum Never {}

pub struct RtcTx(Never);
pub struct RtcRx(Never);
pub struct RtcConn(Never);

impl RtcTx {
    pub async fn write_all(&mut self, _: &[u8]) -> Result<()> {
        match self.0 {}
    }
    pub async fn finish(&mut self) -> Result<()> {
        match self.0 {}
    }
}

impl RtcRx {
    pub async fn read(&mut self, _: &mut [u8]) -> Result<Option<usize>> {
        match self.0 {}
    }
}

impl RtcConn {
    pub async fn connect(_: &str, _: &str) -> Result<Self> {
        bail!("this app can't open links from anywhere yet; use the computer's Tailscale or Wi-Fi address")
    }
    pub fn send_datagram(&self, _: &[u8]) {
        match self.0 {}
    }
    pub async fn receive_datagram(&self) -> Result<Bytes> {
        match self.0 {}
    }
    pub async fn open_bi(&self) -> Result<(RtcTx, RtcRx)> {
        match self.0 {}
    }
    pub async fn open_uni(&self) -> Result<RtcTx> {
        match self.0 {}
    }
    pub async fn accept_uni(&self) -> Result<RtcRx> {
        match self.0 {}
    }
    pub async fn close(&self) {
        match self.0 {}
    }
}
