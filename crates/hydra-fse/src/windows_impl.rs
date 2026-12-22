//! The Windows side: the package registration, Developer Mode and its
//! elevated helper, the selected home app and Xbox mode's state.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Foundation::Uri;
use windows::Management::Deployment::{PackageManager, RegisterPackageOptions};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCSTR, PCWSTR, s, w};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};

use crate::manifest;
use crate::{HELPER_ARGUMENT, HOME_APP_PARAMETERS, Status};

/// Developer Mode: `AllowDevelopmentWithoutDevLicense` = 1 (machine wide,
/// so only an elevated process writes it).
const UNLOCK_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock";
const UNLOCK_VALUE: &str = "AllowDevelopmentWithoutDevLicense";
/// The home app Xbox mode opens: an application user model id.
const GAMING_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\GamingConfiguration";
const GAMING_HOME_VALUE: &str = "GamingHomeApp";
/// Hydra's own note of the home app it replaced.
const HYDRA_KEY: &str = r"Software\HydraLauncher\GamingHome";
const PREVIOUS_HOME_VALUE: &str = "PreviousGamingHomeApp";
const PACKAGE_ROOT_VALUE: &str = "PackageRoot";
/// The folder of the executable the package starts.
const LOCATION_VALUE: &str = "Location";

/// The fallback package root under the data folder.
const DATA_ROOT_DIR: &str = "fse-home";

/// How long the helper keeps Developer Mode on at most, and how long the
/// registration waits for it (the UAC prompt included).
const HELPER_LIFETIME: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_millis(200);

// ---- Xbox mode ----------------------------------------------------------

type BoolFn = unsafe extern "system" fn() -> i32;

/// A function of the gaming experience API set, when this Windows has it.
fn gaming_function(name: PCSTR) -> Option<BoolFn> {
    // SAFETY: an API set name resolved by the loader; the module stays
    // loaded for the life of the process.
    let module = unsafe { LoadLibraryW(w!("api-ms-win-gaming-experience-l1-1-0.dll")) }.ok()?;
    // SAFETY: `module` is a loaded module and `name` a C string.
    let address = unsafe { GetProcAddress(module, name) }?;
    // SAFETY: both functions read here are `BOOL fn(void)`.
    Some(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, BoolFn>(address) })
}

pub fn available() -> bool {
    gaming_function(s!("IsGamingFullScreenExperienceActive")).is_some()
}

pub fn xbox_mode_active() -> bool {
    gaming_function(s!("IsGamingFullScreenExperienceActive"))
        // SAFETY: see `gaming_function`.
        .is_some_and(|function| unsafe { function() } != 0)
}

pub fn launched_as_home_app() -> bool {
    let mut length = 0u32;
    // SAFETY: a null buffer with a zero length asks for the length.
    let _ = unsafe { GetCurrentPackageFullName(&mut length, None) };
    if length == 0 {
        // APPMODEL_ERROR_NO_PACKAGE: started as a plain program
        return false;
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` holds `length` characters.
    let result = unsafe {
        GetCurrentPackageFullName(&mut length, Some(windows::core::PWSTR(buffer.as_mut_ptr())))
    };
    if result.is_err() {
        return false;
    }
    String::from_utf16_lossy(&buffer).starts_with(manifest::PACKAGE_NAME)
}

// ---- the registry ---------------------------------------------------------

fn developer_mode() -> Option<u32> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(UNLOCK_KEY, KEY_READ)
        .ok()?
        .get_value::<u32, _>(UNLOCK_VALUE)
        .ok()
}

fn selected_home_app() -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(GAMING_KEY, KEY_READ)
        .ok()?
        .get_value::<String, _>(GAMING_HOME_VALUE)
        .ok()
        .filter(|value| !value.is_empty())
}

fn hydra_value(name: &str) -> Option<String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(HYDRA_KEY, KEY_READ)
        .ok()?
        .get_value::<String, _>(name)
        .ok()
}

fn set_hydra_value(name: &str, value: Option<&str>) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(HYDRA_KEY)?;
    match value {
        Some(value) => key.set_value(name, &value),
        None => match key.delete_value(name) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

fn select_home_app(app_id: Option<&str>) -> std::io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(GAMING_KEY)?;
    match app_id {
        Some(app_id) => key.set_value(GAMING_HOME_VALUE, &app_id),
        None => match key.delete_value(GAMING_HOME_VALUE) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
    }
}

// ---- the package ----------------------------------------------------------

/// The registered package's (full name, family name), for this user.
struct Registered {
    full_name: String,
    family_name: String,
}

impl Registered {
    fn app_id(&self) -> String {
        format!("{}!{}", self.family_name, manifest::APPLICATION_ID)
    }
}

/// Runs `job` on a thread of its own, in a multithreaded apartment: the
/// deployment calls block, which a UI thread's apartment must not.
fn in_apartment<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    std::thread::spawn(move || {
        // SAFETY: a new thread, initialized once. "Already initialized" is fine.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        job()
    })
    .join()
    .map_err(|_| "the package registration panicked".to_string())?
}

fn error(context: &str, error: windows::core::Error) -> String {
    format!("{context}: {} ({:#010x})", error.message(), error.code().0)
}

fn find_registered() -> Result<Option<Registered>, String> {
    let manager = PackageManager::new().map_err(|e| error("PackageManager", e))?;
    // an empty security id: the current user, which needs no elevation
    let packages = manager
        .FindPackagesByUserSecurityId(&HSTRING::new())
        .map_err(|e| error("FindPackages", e))?;
    for package in packages {
        let Ok(id) = package.Id() else { continue };
        if id.Name().is_ok_and(|name| name == manifest::PACKAGE_NAME) {
            return Ok(Some(Registered {
                full_name: id.FullName().map_err(|e| error("FullName", e))?.to_string(),
                family_name: id
                    .FamilyName()
                    .map_err(|e| error("FamilyName", e))?
                    .to_string(),
            }));
        }
    }
    Ok(None)
}

fn remove_package(full_name: &str) -> Result<(), String> {
    let manager = PackageManager::new().map_err(|e| error("PackageManager", e))?;
    let result = manager
        .RemovePackageAsync(&HSTRING::from(full_name))
        .and_then(|operation| operation.join())
        .map_err(|e| error("RemovePackage", e))?;
    let code = result
        .ExtendedErrorCode()
        .map_err(|e| error("RemovePackage", e))?;
    if code.is_err() {
        let text = result
            .ErrorText()
            .map(|t| t.to_string())
            .unwrap_or_default();
        return Err(format!("RemovePackage: {text} ({:#010x})", code.0));
    }
    Ok(())
}

/// Registers the manifest at `manifest_path` around the files in
/// `external` (the folder of the executable).
fn register_package(manifest_path: &Path, external: &Path) -> Result<(), String> {
    let manager = PackageManager::new().map_err(|e| error("PackageManager", e))?;
    let options = RegisterPackageOptions::new().map_err(|e| error("RegisterPackageOptions", e))?;
    let uri = |path: &Path| {
        Uri::CreateUri(&HSTRING::from(path.as_os_str()))
            .map_err(|e| error(&path.display().to_string(), e))
    };
    options
        .SetDeveloperMode(true)
        .and_then(|()| options.SetForceUpdateFromAnyVersion(true))
        .and_then(|()| options.SetExternalLocationUri(&uri(external).map_err(to_core)?))
        .map_err(|e| error("RegisterPackageOptions", e))?;
    let result = manager
        .RegisterPackageByUriAsync(&uri(manifest_path)?, &options)
        .and_then(|operation| operation.join())
        .map_err(|e| error("RegisterPackage", e))?;
    if result.IsRegistered().unwrap_or(false) {
        return Ok(());
    }
    let text = result
        .ErrorText()
        .map(|t| t.to_string())
        .unwrap_or_default();
    let code = result.ExtendedErrorCode().map(|c| c.0).unwrap_or_default();
    Err(format!("RegisterPackage: {text} ({code:#010x})"))
}

/// A message carried through `windows::core::Error` (the options chain).
fn to_core(message: String) -> windows::core::Error {
    windows::core::Error::new(windows::Win32::Foundation::E_FAIL, message)
}

/// The folder of the executable the registered package starts (noted at the
/// registration; before that note existed, the package's own folder).
fn location() -> Option<PathBuf> {
    hydra_value(LOCATION_VALUE)
        .or_else(|| hydra_value(PACKAGE_ROOT_VALUE))
        .map(PathBuf::from)
}

/// The registered package starts this very executable's folder.
fn registered_here() -> bool {
    let here = std::env::current_exe().ok();
    match (location(), here.as_deref().and_then(Path::parent)) {
        (Some(noted), Some(here)) => {
            noted.to_string_lossy().trim_end_matches('\\').to_lowercase()
                == here.to_string_lossy().trim_end_matches('\\').to_lowercase()
        }
        // no note: nothing says otherwise
        _ => true,
    }
}

/// Xbox mode is set to open Hydra from a folder that is no longer there.
pub fn moved_away() -> bool {
    let selected = matches!(in_apartment(find_registered), Ok(Some(registered))
        if selected_home_app().is_some_and(|app| app == registered.app_id()));
    selected
        && !registered_here()
        && location().is_some_and(|folder| {
            let name = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.file_name().map(|name| folder.join(name)));
            !name.is_some_and(|exe| exe.exists())
        })
}

pub fn status() -> Status {
    if !available() {
        return Status::Unsupported;
    }
    match in_apartment(find_registered) {
        // another copy, or this one before its folder was moved: Xbox mode
        // looks for Hydra there, not here
        Ok(Some(_)) if !registered_here() => Status::NotRegistered,
        Ok(Some(registered)) => Status::Registered {
            selected: selected_home_app().is_some_and(|app| app == registered.app_id()),
        },
        Ok(None) => Status::NotRegistered,
        Err(message) => {
            log::warn!("fse: reading the registration failed: {message}");
            Status::NotRegistered
        }
    }
}

// ---- Developer Mode and the elevated helper -------------------------------

/// The helper's process, kept until the registration is over.
struct Helper {
    process: HANDLE,
    marker: PathBuf,
}

impl Drop for Helper {
    fn drop(&mut self) {
        // the helper puts Developer Mode back once the marker is gone
        let _ = std::fs::remove_file(&self.marker);
        // SAFETY: `process` is the handle ShellExecuteExW returned.
        unsafe {
            WaitForSingleObject(self.process, 10_000);
            let _ = CloseHandle(self.process);
        }
    }
}

fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.encode_wide().chain(std::iter::once(0)).collect()
}

/// Developer Mode on for as long as the returned value lives: `None` when
/// it already was, else the elevated helper holding it.
fn hold_developer_mode() -> Result<Option<Helper>, String> {
    if developer_mode() == Some(1) {
        return Ok(None);
    }
    let executable = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let marker = std::env::temp_dir().join(format!("hydra-fse-{}.marker", std::process::id()));
    std::fs::write(&marker, b"").map_err(|e| format!("{}: {e}", marker.display()))?;
    let file = wide(executable.as_os_str());
    let parameters = wide(std::ffi::OsStr::new(&format!(
        "{HELPER_ARGUMENT} \"{}\"",
        marker.display()
    )));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to outlive the call.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        let _ = std::fs::remove_file(&marker);
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Err(
                "cancelled: Windows needs administrator permission to register Hydra as a home app"
                    .into(),
            );
        }
        return Err(error("starting the elevated helper", e));
    }
    let helper = Helper {
        process: info.hProcess,
        marker,
    };
    let deadline = Instant::now() + HELPER_LIFETIME;
    loop {
        if developer_mode() == Some(1) {
            return Ok(Some(helper));
        }
        // SAFETY: the helper's process handle.
        let exited = unsafe { WaitForSingleObject(helper.process, POLL.as_millis() as u32) };
        if exited == WAIT_OBJECT_0 && developer_mode() != Some(1) {
            return Err("the elevated helper could not turn Developer Mode on".into());
        }
        if Instant::now() > deadline {
            return Err("timed out waiting for the elevated helper".into());
        }
    }
}

/// The elevated helper: Developer Mode on while `marker` exists (and for
/// [`HELPER_LIFETIME`] at most), then the value it found.
pub fn run_helper(marker: Option<&str>) -> i32 {
    let Some(marker) = marker.map(Path::new) else {
        return 2;
    };
    let key = match RegKey::predef(HKEY_LOCAL_MACHINE)
        .create_subkey_with_flags(UNLOCK_KEY, KEY_READ | KEY_SET_VALUE)
    {
        Ok((key, _)) => key,
        Err(_) => return 3,
    };
    let previous = key.get_value::<u32, _>(UNLOCK_VALUE).ok();
    if previous == Some(1) {
        return 0;
    }
    if key.set_value(UNLOCK_VALUE, &1u32).is_err() {
        return 4;
    }
    let deadline = Instant::now() + HELPER_LIFETIME;
    while marker.exists() && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    let restored = match previous {
        Some(value) => key.set_value(UNLOCK_VALUE, &value),
        None => key.delete_value(UNLOCK_VALUE),
    };
    if restored.is_err() { 5 } else { 0 }
}

// ---- register / unregister ------------------------------------------------

pub fn register(data_dir: &Path) -> Result<(), String> {
    if !available() {
        return Err("this Windows has no Xbox mode".into());
    }
    let executable = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let (Some(install_dir), Some(name)) = (
        executable.parent().map(Path::to_path_buf),
        executable
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string),
    ) else {
        return Err(format!("{}: not an executable path", executable.display()));
    };
    // The package root: the install folder (manifest and executable side by
    // side), else a folder of the data directory pointing at it.
    let roots = [install_dir.clone(), data_dir.join(DATA_ROOT_DIR)];

    let _developer_mode = hold_developer_mode()?;
    let previous_home = selected_home_app();
    // Hydra's own id, when an earlier registration is replaced
    let replaced = in_apartment(find_registered)
        .ok()
        .flatten()
        .map(|old| old.app_id());
    let mut last_error = String::new();
    for root in roots {
        let manifest_path = match manifest::write(&root, &name, HOME_APP_PARAMETERS) {
            Ok(path) => path,
            Err(e) => {
                last_error = format!("{}: {e}", root.display());
                log::info!("fse: cannot use {last_error}");
                continue;
            }
        };
        let external = install_dir.clone();
        let attempt = in_apartment(move || {
            if let Some(old) = find_registered()? {
                remove_package(&old.full_name)?;
            }
            register_package(&manifest_path, &external)?;
            find_registered()?
                .ok_or_else(|| "registered, but the package is not listed".to_string())
        });
        match attempt {
            Ok(registered) => {
                let app_id = registered.app_id();
                // keep the home app Hydra replaces, once
                if previous_home.as_deref() != Some(app_id.as_str())
                    && let Some(previous) = &previous_home
                {
                    let _ = set_hydra_value(PREVIOUS_HOME_VALUE, Some(previous));
                }
                let _ = set_hydra_value(PACKAGE_ROOT_VALUE, root.to_str());
                let _ = set_hydra_value(LOCATION_VALUE, install_dir.to_str());
                select_home_app(Some(&app_id))
                    .map_err(|e| format!("selecting the home app: {e}"))?;
                log::info!("fse: registered {app_id} at {}", root.display());
                return Ok(());
            }
            Err(message) => {
                log::warn!("fse: registering at {} failed: {message}", root.display());
                manifest::remove(&root);
                last_error = message;
            }
        }
    }
    // the earlier registration may be gone by now: Xbox mode must not be left
    // opening an app that isn't there
    if replaced.is_some()
        && selected_home_app() == replaced
        && matches!(in_apartment(find_registered), Ok(None))
        && let Err(e) = select_home_app(hydra_value(PREVIOUS_HOME_VALUE).as_deref())
    {
        log::warn!("fse: restoring the home app: {e}");
    }
    Err(last_error)
}

/// Writes the package's files again when they are gone: replacing Hydra's
/// folder by a newer one takes them away, and Windows still reads them from
/// there.
pub fn repair() {
    if !registered_here() {
        return;
    }
    let Some(root) = hydra_value(PACKAGE_ROOT_VALUE).map(PathBuf::from) else {
        return;
    };
    if root.join(manifest::MANIFEST_FILE).exists() {
        return;
    }
    let executable = std::env::current_exe().ok();
    let Some(name) = executable
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
    else {
        return;
    };
    match manifest::write(&root, name, HOME_APP_PARAMETERS) {
        Ok(_) => log::info!("fse: package files restored at {}", root.display()),
        Err(e) => log::warn!("fse: restoring {}: {e}", root.display()),
    }
}

pub fn unregister() -> Result<(), String> {
    let removed = in_apartment(|| {
        let Some(registered) = find_registered()? else {
            return Ok(None);
        };
        remove_package(&registered.full_name)?;
        Ok(Some(registered.app_id()))
    })?;
    if let Some(app_id) = removed
        && selected_home_app().as_deref() == Some(app_id.as_str())
    {
        // back to the home app from before (the Xbox app when there was none)
        let previous = hydra_value(PREVIOUS_HOME_VALUE);
        select_home_app(previous.as_deref()).map_err(|e| format!("restoring the home app: {e}"))?;
    }
    if let Some(root) = hydra_value(PACKAGE_ROOT_VALUE) {
        manifest::remove(Path::new(&root));
    }
    let _ = set_hydra_value(PREVIOUS_HOME_VALUE, None);
    let _ = set_hydra_value(PACKAGE_ROOT_VALUE, None);
    let _ = set_hydra_value(LOCATION_VALUE, None);
    log::info!("fse: unregistered");
    Ok(())
}
