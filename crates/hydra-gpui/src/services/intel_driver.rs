//! Intel's graphics driver: the one installed, and the newest one Intel
//! publishes for this very card, from the list its own Driver & Support
//! Assistant reads. Its installer is downloaded, checked (Intel's
//! signature) and opened.

use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::setup_file::{self, newer, redraw};

const LIST_URL: &str = "https://dsadata.intel.com/data/en";
const DOWNLOADS: &str = "https://downloadmirror.intel.com/";
const PUBLISHER: &str = "Intel Corporation";
/// The time before the list is asked for again.
const FRESH: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: Option<String>,
    url: String,
    size: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Work {
    #[default]
    None,
    Checking,
    /// 0 to 1.
    Downloading(f32),
    Installing,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// The card's hardware id and driver, for an Intel one.
    pub installed: Option<(String, String)>,
    pub latest: Option<Release>,
    pub work: Work,
    pub failed: bool,
    checked: Option<Instant>,
}

impl State {
    pub fn update_ready(&self) -> bool {
        match (&self.installed, &self.latest) {
            (Some((_, installed)), Some(latest)) => newer(&latest.version, installed),
            _ => false,
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn state() -> State {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

fn update(change: impl FnOnce(&mut State)) {
    change(
        STATE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(Default::default),
    );
    redraw();
}

/// Looks for a newer driver (`now`: also when it was just looked for).
pub fn check(now: bool) {
    {
        let state = state();
        let fresh = state.checked.is_some_and(|at| at.elapsed() < FRESH);
        if state.work != Work::None || (fresh && !now) {
            return;
        }
    }
    update(|state| {
        state.work = Work::Checking;
        state.failed = false;
        state.checked = Some(Instant::now());
    });
    std::thread::spawn(|| {
        let installed = installed();
        let latest = installed.as_ref().map(|(device, _)| {
            list().map(|list| find(&list, device))
        });
        update(|state| {
            state.installed = installed;
            state.work = Work::None;
            match latest {
                Some(Ok(latest)) => state.latest = latest,
                Some(Err(error)) => {
                    log::warn!("Intel driver: {error}");
                    state.failed = true;
                    state.checked = None;
                }
                None => {}
            }
        });
    });
}

/// Downloads the newest driver's installer, checks it and opens it.
pub fn install() {
    let State {
        latest: Some(release),
        work: Work::None,
        ..
    } = state()
    else {
        return;
    };
    if hydra_core::test_mode::block("Intel driver installer") {
        return;
    }
    update(|state| {
        state.work = Work::Downloading(0.);
        state.failed = false;
    });
    std::thread::spawn(move || {
        let file = std::env::temp_dir()
            .join("hydra-drivers")
            .join(format!("intel_{}.exe", release.version));
        let result = setup_file::download(&release.url, release.size, &file, |progress| {
            update(|state| state.work = Work::Downloading(progress))
        })
        .and_then(|()| setup_file::signed_by(&file, PUBLISHER))
        .and_then(|()| {
            update(|state| state.work = Work::Installing);
            setup_file::run(&file)
        });
        let _ = std::fs::remove_file(&file);
        if let Err(error) = &result {
            log::error!("Intel driver: {error}");
        }
        let installed = installed();
        update(|state| {
            state.work = Work::None;
            state.failed = result.is_err();
            state.installed = installed;
        });
    });
}

fn list() -> Result<Value, String> {
    let bytes = hydra_update::client()
        .get(LIST_URL)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut text = String::new();
    archive
        .by_name("software-configurations.json")
        .map_err(|e| e.to_string())?
        .take(64 << 20)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// The newest finished driver for `device` ("VEN_8086&DEV_64A0").
fn find(list: &Value, device: &str) -> Option<Release> {
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let mut best: Option<Release> = None;
    for package in list.as_array()? {
        if package.get("IsBeta").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let components = package.get("Components").and_then(Value::as_array);
        let Some(component) = components.into_iter().flatten().find(|c| {
            c.get("Category").and_then(Value::as_str) == Some("Graphics")
                && c.get("DetectionValues")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| {
                        ids.iter()
                            .filter_map(Value::as_str)
                            .any(|id| id.eq_ignore_ascii_case(device))
                    })
        }) else {
            continue;
        };
        let Some(version) = text(component, "Version") else {
            continue;
        };
        let file = package
            .get("Files")
            .and_then(Value::as_array)
            .and_then(|files| {
                files.iter().find(|f| {
                    text(f, "Url").is_some_and(|u| u.starts_with(DOWNLOADS) && u.ends_with(".exe"))
                        && f.get("OperatingSystems")
                            .and_then(Value::as_array)
                            .is_some_and(|list| {
                                list.iter()
                                    .filter_map(Value::as_str)
                                    .any(|os| os.starts_with("windows-11") && os.ends_with("-64"))
                            })
                })
            });
        let Some(file) = file else { continue };
        if best.as_ref().is_none_or(|b| newer(&version, &b.version)) {
            best = Some(Release {
                version,
                date: text(package, "DisplayReleaseDate")
                    .map(|date| date.chars().take(10).collect()),
                url: text(file, "Url")?,
                size: file.get("Size").and_then(Value::as_u64).unwrap_or(0),
            });
        }
    }
    best
}

/// "pci\ven_8086&dev_64a0&subsys_..." as "VEN_8086&DEV_64A0", for an Intel
/// card.
#[cfg_attr(not(windows), allow(dead_code))]
fn intel_device(id: &str) -> Option<String> {
    let id = id.to_ascii_uppercase();
    let id = id.strip_prefix("PCI\\")?;
    let mut parts = id.split('&');
    let (vendor, device) = (parts.next()?, parts.next()?);
    (vendor == "VEN_8086" && device.starts_with("DEV_")).then(|| format!("{vendor}&{device}"))
}

#[cfg(windows)]
fn installed() -> Option<(String, String)> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let class = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        )
        .ok()?;
    class
        .enum_keys()
        .flatten()
        .filter_map(|name| {
            let key = class.open_subkey(name).ok()?;
            let device = intel_device(&key.get_value::<String, _>("MatchingDeviceId").ok()?)?;
            Some((device, key.get_value::<String, _>("DriverVersion").ok()?))
        })
        // an old card's key may be left behind
        .reduce(|a, b| if newer(&b.1, &a.1) { b } else { a })
}

/// HYDRA_DEV_INTEL_DRIVER=<version>: as if an Arc 140V had that one.
#[cfg(not(windows))]
fn installed() -> Option<(String, String)> {
    let version = std::env::var("HYDRA_DEV_INTEL_DRIVER").ok()?;
    Some(("VEN_8086&DEV_64A0".into(), version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices() {
        assert_eq!(
            intel_device(r"pci\ven_8086&dev_64a0&subsys_14321462").as_deref(),
            Some("VEN_8086&DEV_64A0")
        );
        assert_eq!(intel_device(r"PCI\VEN_1002&DEV_150E"), None);
        assert_eq!(intel_device("root\\basicdisplay"), None);
    }

    #[test]
    fn picks_the_newest_finished_driver() {
        let package = |version: &str, beta: bool, device: &str| {
            serde_json::json!({
                "IsBeta": beta,
                "DisplayReleaseDate": "2026-12-11T00:00:00Z",
                "Components": [{ "Category": "Graphics", "Version": version, "DetectionValues": [device] }],
                "Files": [{
                    "Url": format!("https://downloadmirror.intel.com/1/{version}.exe"),
                    "Size": 9,
                    "OperatingSystems": ["windows-11-24h2-64"],
                }],
            })
        };
        let list = Value::Array(vec![
            package("32.0.101.9150", false, "VEN_8086&DEV_64A0"),
            package("32.0.101.9261", false, "VEN_8086&DEV_64A0"),
            package("32.0.101.9999", true, "VEN_8086&DEV_64A0"),
            package("33.0.0.1", false, "VEN_8086&DEV_0001"),
        ]);
        let found = find(&list, "VEN_8086&DEV_64A0").unwrap();
        assert_eq!(found.version, "32.0.101.9261");
        assert_eq!(found.date.as_deref(), Some("2026-12-11"));
        assert!(find(&list, "VEN_8086&DEV_0002").is_none());
    }
}
