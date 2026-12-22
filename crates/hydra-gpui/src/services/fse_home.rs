//! Hydra as the home app of Windows' Xbox mode (`hydra-fse`): the state the
//! Big Picture settings show, the switch that changes it, and the
//! `--fse-home` command line.
//!
//! Reading the registration asks Windows for the user's packages and
//! changing it may wait on the UAC prompt, so both run off the UI thread;
//! the settings read the last known state.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::App;
use hydra_bp_data::toast::ToastOptions;
use hydra_fse::Status;

/// `--fse-home register|unregister|status`: the same switch from a
/// terminal, for testing and for installers.
pub const ARGUMENT: &str = "--fse-home";

static STATUS: Mutex<Status> = Mutex::new(Status::Unsupported);
static BUSY: AtomicBool = AtomicBool::new(false);
static DATA_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn store(status: Status) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status;
}

/// Reads the registration once the app is up (a no-op outside Windows).
pub fn init(user_data: &std::path::Path) {
    *DATA_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(user_data.to_path_buf());
    if !hydra_fse::available() {
        return;
    }
    std::thread::spawn(|| {
        let status = hydra_fse::status();
        if status.is_registered() {
            hydra_fse::repair();
        }
        store(status);
        crate::ui_thread::invoke(redraw);
        if hydra_fse::moved_away() {
            log::warn!("fse: Xbox mode opens Hydra from a folder that is gone");
            tell_moved();
        }
    });
}

/// Tells that Xbox mode no longer finds Hydra, once Big Picture is there to
/// show it (and only then: elsewhere there is no switch to turn on).
fn tell_moved() {
    static TOLD: AtomicBool = AtomicBool::new(false);
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_secs(2));
        crate::ui_thread::invoke(|cx| {
            if crate::big_picture::root().is_none() || TOLD.swap(true, Ordering::Relaxed) {
                return;
            }
            crate::big_picture::components::toast::show_warning(
                crate::app::tr_or(
                    "big_picture.xbox_mode_moved_title",
                    "Xbox mode can't find Hydra",
                )
                .to_string(),
                ToastOptions {
                    message: Some(
                        crate::app::tr_or(
                            "big_picture.xbox_mode_moved_message",
                            "Hydra's folder has moved. Turn on \u{201c}Use Hydra as the Xbox mode home app\u{201d} again in Settings > Big Picture.",
                        )
                        .to_string(),
                    ),
                    duration: Some(15000),
                    ..Default::default()
                },
                cx,
            );
        });
        if TOLD.load(Ordering::Relaxed) {
            return;
        }
    }
}

fn redraw(cx: &mut App) {
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |_, cx| cx.notify());
    }
}

/// The last known state: [`Status::Unsupported`] hides the setting.
pub fn status() -> Status {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A change is running (the setting is disabled meanwhile).
pub fn busy() -> bool {
    BUSY.load(Ordering::Relaxed)
}

/// Registers or removes Hydra as a home app, then redraws the settings;
/// a failure shows as a toast.
pub fn set(enabled: bool, cx: &mut App) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    redraw(cx);
    let data_dir = DATA_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    std::thread::spawn(move || {
        let result = match (enabled, data_dir) {
            (true, Some(data_dir)) => hydra_fse::register(&data_dir),
            (true, None) => Err("no data folder".into()),
            (false, _) => hydra_fse::unregister(),
        };
        if let Err(message) = &result {
            log::warn!("fse: {message}");
        }
        store(hydra_fse::status());
        BUSY.store(false, Ordering::Relaxed);
        crate::ui_thread::invoke(move |cx| {
            if let Err(message) = result {
                crate::big_picture::components::toast::show_error(
                    crate::app::tr_or(
                        "big_picture.settings_xbox_mode_home_failed",
                        "Could not change the Xbox mode home app",
                    )
                    .to_string(),
                    ToastOptions {
                        message: Some(message),
                        duration: Some(8000),
                        ..Default::default()
                    },
                    cx,
                );
            }
            redraw(cx);
        });
    });
}

/// `--fse-home <action>` among `args` (without the program name): runs it
/// and returns the exit code, before the window and the instance lock.
pub fn run_command_if_requested(args: &[String], user_data: &std::path::Path) -> Option<i32> {
    let position = args.iter().position(|arg| arg == ARGUMENT)?;
    let action = args
        .get(position + 1)
        .map(String::as_str)
        .unwrap_or("status");
    let result = match action {
        "register" => hydra_fse::register(user_data),
        "unregister" => hydra_fse::unregister(),
        "status" => Ok(()),
        other => Err(format!(
            "unknown action {other:?} (register, unregister or status)"
        )),
    };
    eprintln!(
        "fse-home: xbox mode available: {}, active: {}, started as home app: {}",
        hydra_fse::available(),
        hydra_fse::xbox_mode_active(),
        hydra_fse::launched_as_home_app()
    );
    eprintln!("fse-home: {:?}", hydra_fse::status());
    match result {
        Ok(()) => Some(0),
        Err(message) => {
            eprintln!("fse-home: {action} failed: {message}");
            Some(1)
        }
    }
}
