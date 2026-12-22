//! Hydra as the home app of Windows' Xbox mode (the gaming full screen
//! experience, FSE): the mode boots into a "home app" instead of the
//! desktop, and lists the apps that may be one under Settings > Gaming.
//!
//! An app is listed when a package of its own declares the
//! `windows.gamingApp` app extension and holds the
//! `Microsoft.appCategory.gamingHome` custom capability. Hydra is not an
//! MSIX package, so [`register`] registers a package "with external
//! location" around the installed executable: a manifest, three logos and
//! the capability descriptor (`assets/`), nothing else. The descriptor is
//! the development one, which Windows accepts only while Developer Mode is
//! on: when it is off, an elevated copy of Hydra ([`HELPER_ARGUMENT`]) turns
//! it on for the registration and puts the old value back.
//!
//! Everything here is a no-op that reports [`Status::Unsupported`] outside
//! Windows.

use std::path::Path;

#[cfg_attr(not(windows), allow(dead_code))]
mod manifest;
#[cfg(windows)]
mod windows_impl;

/// The switch of the elevated helper: `--fse-home-helper <marker file>`.
/// It holds Developer Mode on while the marker file exists.
pub const HELPER_ARGUMENT: &str = "--fse-home-helper";

/// The switch the registered package starts Hydra with.
pub const HOME_APP_PARAMETERS: &str = "--big-picture";

/// Whether Hydra is an Xbox mode home app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not Windows, or a Windows without Xbox mode.
    Unsupported,
    NotRegistered,
    /// Listed under "Choose home app"; `selected` when it is the one
    /// Xbox mode opens.
    Registered {
        selected: bool,
    },
}

impl Status {
    pub fn is_registered(self) -> bool {
        matches!(self, Status::Registered { .. })
    }
}

/// This Windows has Xbox mode's API (it may still be off on this device).
pub fn available() -> bool {
    #[cfg(windows)]
    {
        windows_impl::available()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Xbox mode is on right now.
pub fn xbox_mode_active() -> bool {
    #[cfg(windows)]
    {
        windows_impl::xbox_mode_active()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// This process was started through the registered package (Xbox mode
/// opening its home app), whatever its arguments say.
pub fn launched_as_home_app() -> bool {
    #[cfg(windows)]
    {
        windows_impl::launched_as_home_app()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Hydra should open in Big Picture: Xbox mode started it, or is on.
pub fn wants_big_picture() -> bool {
    launched_as_home_app() || xbox_mode_active()
}

pub fn status() -> Status {
    #[cfg(windows)]
    {
        windows_impl::status()
    }
    #[cfg(not(windows))]
    {
        Status::Unsupported
    }
}

/// Registers the running executable as a home app and selects it.
/// `data_dir` holds the package files when the install folder cannot be
/// written. Blocks (it may show the UAC prompt): call it off the UI thread.
pub fn register(data_dir: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::register(data_dir)
    }
    #[cfg(not(windows))]
    {
        let _ = data_dir;
        Err("Xbox mode is a Windows feature".into())
    }
}

/// Xbox mode is set to open Hydra from a folder that is no longer there (its
/// folder was moved or renamed): it opens nothing until Hydra is registered
/// again.
pub fn moved_away() -> bool {
    #[cfg(windows)]
    {
        windows_impl::moved_away()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Puts back the registered package's files when they are gone (Hydra's
/// folder replaced by a newer copy). Nothing to do when not registered.
pub fn repair() {
    #[cfg(windows)]
    windows_impl::repair();
}

/// Removes the registration and puts back the home app selected before.
pub fn unregister() -> Result<(), String> {
    #[cfg(windows)]
    {
        windows_impl::unregister()
    }
    #[cfg(not(windows))]
    {
        Err("Xbox mode is a Windows feature".into())
    }
}

/// The elevated helper's whole run, when `args` (without the program name)
/// ask for it: the caller exits with the returned code before anything
/// else starts.
pub fn run_helper_if_requested(args: &[String]) -> Option<i32> {
    let position = args.iter().position(|arg| arg == HELPER_ARGUMENT)?;
    #[cfg(windows)]
    {
        Some(windows_impl::run_helper(
            args.get(position + 1).map(String::as_str),
        ))
    }
    #[cfg(not(windows))]
    {
        let _ = position;
        Some(1)
    }
}
