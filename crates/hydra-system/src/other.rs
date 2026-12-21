//! Platforms without an implementation: nothing to read, nothing to set.

use crate::{Battery, Disk, Gpu, Link, RadioKind, Radios, SettingsPage, Volume};

const UNSUPPORTED: &str = "not available on this system";

pub fn battery() -> Option<Battery> {
    None
}
pub fn link() -> Link {
    Link::Wired
}
pub fn radios() -> Radios {
    Radios::default()
}
pub fn set_radio(_: RadioKind, _: bool) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn volume() -> Option<Volume> {
    None
}
pub fn set_volume(_: u8) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn set_muted(_: bool) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn brightness() -> Option<u8> {
    None
}
pub fn set_brightness(_: u8) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn system_disk() -> Option<Disk> {
    None
}
pub fn gpus() -> Vec<Gpu> {
    Vec::new()
}
pub fn open_settings(_: SettingsPage) -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn check_system_updates() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
