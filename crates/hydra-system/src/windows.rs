//! Windows: the power status, the connection profile, the radios, the
//! default audio endpoint, and PowerShell's CIM for what only WMI knows
//! (the panel's brightness, the display adapters).

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind as WinRadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

use crate::{Battery, Disk, Gpu, Link, RadioKind, Radios, SettingsPage, Volume};

/// `CREATE_NO_WINDOW`: PowerShell without a console flashing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn text(error: windows::core::Error) -> String {
    format!("{} ({:#010x})", error.message(), error.code().0)
}

/// COM on this thread (the callers are worker threads; "already
/// initialized" is fine).
fn com() {
    // SAFETY: initializes COM for the calling thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

// ---- battery --------------------------------------------------------------

pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid out pointer.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    // 128: no system battery; 255: unknown
    if status.BatteryFlag & 128 != 0 || status.BatteryFlag == 255 || status.BatteryLifePercent > 100
    {
        return None;
    }
    Some(Battery {
        percent: status.BatteryLifePercent,
        plugged: status.ACLineStatus == 1,
        minutes_left: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime / 60),
    })
}

// ---- network --------------------------------------------------------------

pub fn link() -> Link {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return Link::Offline;
    };
    if profile.IsWlanConnectionProfile().unwrap_or(false) {
        let bars = profile
            .GetSignalBars()
            .and_then(|bars| bars.Value())
            // 1 to 5 on Windows
            .map(|bars| bars.saturating_sub(1).min(4))
            .unwrap_or(3);
        return Link::Wifi {
            bars,
            name: profile
                .ProfileName()
                .map(|n| n.to_string())
                .unwrap_or_default(),
        };
    }
    Link::Wired
}

// ---- radios ---------------------------------------------------------------

fn radio(kind: RadioKind) -> Result<Option<Radio>, String> {
    let wanted = match kind {
        RadioKind::Wifi => WinRadioKind::WiFi,
        RadioKind::Bluetooth => WinRadioKind::Bluetooth,
    };
    let radios = Radio::GetRadiosAsync()
        .and_then(|operation| operation.join())
        .map_err(text)?;
    for radio in radios {
        if radio.Kind().is_ok_and(|kind| kind == wanted) {
            return Ok(Some(radio));
        }
    }
    Ok(None)
}

pub fn radios() -> Radios {
    let state = |kind| {
        radio(kind)
            .ok()
            .flatten()
            .and_then(|radio| radio.State().ok())
            .map(|state| state == RadioState::On)
    };
    Radios {
        wifi: state(RadioKind::Wifi),
        bluetooth: state(RadioKind::Bluetooth),
    }
}

pub fn set_radio(kind: RadioKind, on: bool) -> Result<(), String> {
    let access = Radio::RequestAccessAsync()
        .and_then(|operation| operation.join())
        .map_err(text)?;
    if access != RadioAccessStatus::Allowed {
        return Err(
            "Windows does not let apps switch the radios (Settings > Privacy > Radios)".into(),
        );
    }
    let radio = radio(kind)?.ok_or("this device has no such radio")?;
    let state = if on { RadioState::On } else { RadioState::Off };
    let result = radio
        .SetStateAsync(state)
        .and_then(|operation| operation.join())
        .map_err(text)?;
    if result != RadioAccessStatus::Allowed {
        return Err("Windows refused to switch the radio".into());
    }
    Ok(())
}

// ---- volume ---------------------------------------------------------------

fn endpoint() -> Result<IAudioEndpointVolume, String> {
    com();
    // SAFETY: plain COM activation of the default render endpoint.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(text)?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(text)?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(text)
    }
}

pub fn volume() -> Option<Volume> {
    let endpoint = endpoint().ok()?;
    // SAFETY: `endpoint` is a live interface.
    unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some(Volume {
            level: (level * 100.).round().clamp(0., 100.) as u8,
            muted,
        })
    }
}

pub fn set_volume(level: u8) -> Result<(), String> {
    let endpoint = endpoint()?;
    // SAFETY: `endpoint` is a live interface; no event context.
    unsafe {
        endpoint
            .SetMasterVolumeLevelScalar(f32::from(level) / 100., std::ptr::null())
            .map_err(text)
    }
}

pub fn set_muted(muted: bool) -> Result<(), String> {
    let endpoint = endpoint()?;
    // SAFETY: as in `set_volume`.
    unsafe { endpoint.SetMute(muted, std::ptr::null()).map_err(text) }
}

// ---- PowerShell (CIM) -----------------------------------------------------

fn powershell(script: &str) -> Result<String, String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("powershell: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub fn brightness() -> Option<u8> {
    powershell(
        "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness",
    )
    .ok()?
    .parse::<u8>()
    .ok()
    .map(|level| level.min(100))
}

pub fn set_brightness(level: u8) -> Result<(), String> {
    powershell(&format!(
        "$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction Stop | Select-Object -First 1; Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0;Brightness=[byte]{level}}} | Out-Null"
    ))
    .map(|_| ())
}

pub fn gpus() -> Vec<Gpu> {
    // one adapter a line: name|version|yyyy-MM-dd
    let Ok(lines) = powershell(
        "Get-CimInstance Win32_VideoController | ForEach-Object { $d = if ($_.DriverDate) { $_.DriverDate.ToString('yyyy-MM-dd') } else { '' }; \"$($_.Name)|$($_.DriverVersion)|$d\" }",
    ) else {
        return Vec::new();
    };
    lines
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split('|');
            let name = parts.next()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let driver_version = parts.next().unwrap_or_default().trim().to_string();
            let driver_date = parts
                .next()
                .map(str::trim)
                .filter(|date| !date.is_empty())
                .map(str::to_string);
            Some(Gpu {
                vendor: crate::gpu_vendor(&name),
                name,
                driver_version,
                driver_date,
            })
        })
        .collect()
}

// ---- storage --------------------------------------------------------------

pub fn system_disk() -> Option<Disk> {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let root = HSTRING::from(format!("{drive}\\"));
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is a null-terminated path; the out pointers are valid.
    unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None) }.ok()?;
    Some(Disk { free, total })
}

// ---- the system's settings -------------------------------------------------

fn open(uri: &str) -> Result<(), String> {
    let uri = HSTRING::from(uri);
    // SAFETY: the strings outlive the call.
    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &uri,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // above 32: started
    if instance.0 as usize > 32 {
        Ok(())
    } else {
        Err(format!("could not open {uri}"))
    }
}

pub fn open_settings(page: SettingsPage) -> Result<(), String> {
    open(match page {
        SettingsPage::Wifi => "ms-settings:network-wifi",
        SettingsPage::Bluetooth => "ms-settings:bluetooth",
        SettingsPage::Display => "ms-settings:display",
        SettingsPage::Sound => "ms-settings:sound",
        SettingsPage::Power => "ms-settings:powersleep",
        SettingsPage::Storage => "ms-settings:storagesense",
        SettingsPage::Updates => "ms-settings:windowsupdate",
        SettingsPage::Controllers => "ms-settings:devices-controllersandsensors",
        SettingsPage::DateTime => "ms-settings:dateandtime",
    })
}

pub fn check_system_updates() -> Result<(), String> {
    // the page that searches as it opens
    open("ms-settings:windowsupdate-action")
}
