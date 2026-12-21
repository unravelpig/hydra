//! Linux: the battery and the network from sysfs and procfs. The rest is
//! left to the desktop (or to SteamOS), so those rows are hidden.

use std::path::Path;

use crate::{Battery, Disk, Gpu, Link, RadioKind, Radios, SettingsPage, Volume};

const UNSUPPORTED: &str = "not available on Linux yet";

fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

pub fn battery() -> Option<Battery> {
    let supplies = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for supply in supplies.flatten() {
        let path = supply.path();
        if read(&path.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        // a mouse's or a controller's battery is not the device's
        if read(&path.join("scope")).as_deref() == Some("Device") {
            continue;
        }
        let Some(percent) = read(&path.join("capacity")).and_then(|c| c.parse::<u8>().ok()) else {
            continue;
        };
        let status = read(&path.join("status")).unwrap_or_default();
        return Some(Battery {
            percent: percent.min(100),
            plugged: matches!(status.as_str(), "Charging" | "Full" | "Not charging"),
            minutes_left: None,
        });
    }
    None
}

/// The signal of `interface`, 0 to 100, from /proc/net/wireless (the link
/// quality is out of 70).
fn wireless_signal(interface: &str) -> Option<u32> {
    let table = std::fs::read_to_string("/proc/net/wireless").ok()?;
    let line = table
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("{interface}:")))?;
    let quality: f32 = line
        .split_whitespace()
        .nth(2)?
        .trim_end_matches('.')
        .parse()
        .ok()?;
    Some((quality / 70. * 100.).clamp(0., 100.) as u32)
}

pub fn link() -> Link {
    let Ok(interfaces) = std::fs::read_dir("/sys/class/net") else {
        return Link::Offline;
    };
    let mut wired = false;
    for interface in interfaces.flatten() {
        let name = interface.file_name().to_string_lossy().to_string();
        let path = interface.path();
        // virtual interfaces (lo, docker, tailscale) have no device
        if name == "lo" || !path.join("device").exists() {
            continue;
        }
        if read(&path.join("operstate")).as_deref() != Some("up") {
            continue;
        }
        if path.join("wireless").exists() {
            return Link::Wifi {
                bars: crate::bars(wireless_signal(&name).unwrap_or(60)),
                name: String::new(),
            };
        }
        wired = true;
    }
    if wired { Link::Wired } else { Link::Offline }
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
