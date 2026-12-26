//! The device around Hydra: what a handheld's launcher shows and changes
//! without leaving for the desktop. Battery and network for the status
//! bar; radios, volume, brightness, storage and the graphics driver for
//! the System settings; and the system's own settings pages for the rest.
//!
//! Every read returns `None` (or an empty list) where the platform has no
//! answer, and the UI hides that row. Reads and writes may block for a
//! moment (a WinRT call, a PowerShell query): call them off the UI thread.
//!
//! `HYDRA_SYSTEM_DEMO=1` answers every read with fixed values, to look at
//! the UI on a desktop.

use std::sync::atomic::{AtomicU8, Ordering};

pub mod display;
pub mod program_window;
pub mod touch_keyboard;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(not(any(windows, target_os = "linux")))]
#[path = "other.rs"]
mod platform;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// 0 to 100.
    pub percent: u8,
    /// On external power (charging, or full and plugged in).
    pub plugged: bool,
    /// The system's estimate of the time left on battery.
    pub minutes_left: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Offline,
    Wired,
    /// `bars`: 0 to 4.
    Wifi {
        bars: u8,
        name: String,
    },
}

/// What the status bar shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    pub battery: Option<Battery>,
    pub link: Link,
    /// Bluetooth is on.
    pub bluetooth: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioKind {
    Wifi,
    Bluetooth,
}

/// The radios' switches: `None` when the device has no such radio (or the
/// platform cannot switch it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// 0 to 100.
    pub level: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Intel,
    Amd,
    Nvidia,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub vendor: GpuVendor,
    pub driver_version: String,
    /// `YYYY-MM-DD`.
    pub driver_date: Option<String>,
}

impl Gpu {
    /// Where the vendor publishes this card's drivers.
    pub fn driver_page(&self) -> Option<&'static str> {
        match self.vendor {
            GpuVendor::Intel => Some("https://www.intel.com/content/www/us/en/support/detect.html"),
            GpuVendor::Amd => Some("https://www.amd.com/en/support/download/drivers.html"),
            GpuVendor::Nvidia => Some("https://www.nvidia.com/en-us/drivers/"),
            GpuVendor::Other => None,
        }
    }
}

pub fn gpu_vendor(name: &str) -> GpuVendor {
    let name = name.to_ascii_lowercase();
    if name.contains("intel") {
        GpuVendor::Intel
    } else if name.contains("nvidia") || name.contains("geforce") {
        GpuVendor::Nvidia
    } else if name.contains("amd") || name.contains("radeon") {
        GpuVendor::Amd
    } else {
        GpuVendor::Other
    }
}

/// The system's own settings pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    Wifi,
    Bluetooth,
    Display,
    Sound,
    Power,
    Storage,
    Updates,
    Controllers,
    DateTime,
}

/// The levels the demo answers with, once changed.
static DEMO_VOLUME: AtomicU8 = AtomicU8::new(60);
static DEMO_BRIGHTNESS: AtomicU8 = AtomicU8::new(70);

fn demo() -> bool {
    std::env::var("HYDRA_SYSTEM_DEMO").is_ok_and(|v| v == "1")
}

/// The device runs on a battery (a handheld or a laptop).
pub fn has_battery() -> bool {
    demo() || platform::battery().is_some()
}

pub fn status() -> Status {
    if demo() {
        return Status {
            battery: Some(Battery {
                percent: 78,
                plugged: false,
                minutes_left: Some(170),
            }),
            link: Link::Wifi {
                bars: 3,
                name: "Home 5G".into(),
            },
            bluetooth: true,
        };
    }
    Status {
        battery: platform::battery(),
        link: platform::link(),
        bluetooth: platform::radios().bluetooth == Some(true),
    }
}

pub fn radios() -> Radios {
    if demo() {
        return Radios {
            wifi: Some(true),
            bluetooth: Some(true),
        };
    }
    platform::radios()
}

pub fn set_radio(kind: RadioKind, on: bool) -> Result<(), String> {
    platform::set_radio(kind, on)
}

pub fn volume() -> Option<Volume> {
    if demo() {
        return Some(Volume {
            level: DEMO_VOLUME.load(Ordering::Relaxed),
            muted: false,
        });
    }
    platform::volume()
}

/// `level`: 0 to 100.
pub fn set_volume(level: u8) -> Result<(), String> {
    if demo() {
        DEMO_VOLUME.store(level.min(100), Ordering::Relaxed);
        return Ok(());
    }
    platform::set_volume(level.min(100))
}

pub fn set_muted(muted: bool) -> Result<(), String> {
    if demo() {
        return Ok(());
    }
    platform::set_muted(muted)
}

/// The built-in screen's brightness, 0 to 100.
pub fn brightness() -> Option<u8> {
    if demo() {
        return Some(DEMO_BRIGHTNESS.load(Ordering::Relaxed));
    }
    platform::brightness()
}

pub fn set_brightness(level: u8) -> Result<(), String> {
    if demo() {
        DEMO_BRIGHTNESS.store(level.min(100), Ordering::Relaxed);
        return Ok(());
    }
    platform::set_brightness(level.min(100))
}

/// The disk the system is on.
pub fn system_disk() -> Option<Disk> {
    if demo() {
        return Some(Disk {
            free: 212 << 30,
            total: 954 << 30,
        });
    }
    platform::system_disk()
}

pub fn gpus() -> Vec<Gpu> {
    if demo() {
        return vec![Gpu {
            name: "Intel(R) Arc(TM) 140V GPU".into(),
            vendor: GpuVendor::Intel,
            driver_version: "32.0.101.6913".into(),
            driver_date: Some("2026-10-02".into()),
        }];
    }
    platform::gpus()
}

/// Opens one of the system's settings pages.
pub fn open_settings(page: SettingsPage) -> Result<(), String> {
    platform::open_settings(page)
}

/// Asks the system to look for its own updates now, and opens its page.
pub fn check_system_updates() -> Result<(), String> {
    platform::check_system_updates()
}

/// 0 to 4 bars for a 0 to 100 signal.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn bars(percent: u32) -> u8 {
    match percent {
        0..=19 => 0,
        20..=39 => 1,
        40..=59 => 2,
        60..=79 => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendors() {
        assert_eq!(gpu_vendor("Intel(R) Arc(TM) 140V GPU"), GpuVendor::Intel);
        assert_eq!(gpu_vendor("AMD Radeon 890M"), GpuVendor::Amd);
        assert_eq!(gpu_vendor("NVIDIA GeForce RTX 4060"), GpuVendor::Nvidia);
        assert_eq!(gpu_vendor("Microsoft Basic Display"), GpuVendor::Other);
    }

    #[test]
    fn signal_bars() {
        assert_eq!(bars(0), 0);
        assert_eq!(bars(45), 2);
        assert_eq!(bars(100), 4);
    }
}
