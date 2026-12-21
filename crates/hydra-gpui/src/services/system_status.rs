//! The device's status for Big Picture's status bar (`hydra-system`): the
//! battery and the network, read every few seconds on a thread of its own
//! while Big Picture is open, and the minute, so the clock redraws.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hydra_system::Status;

const INTERVAL: Duration = Duration::from_secs(5);

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static STARTED: AtomicBool = AtomicBool::new(false);
/// The status bar drew since the last read: nothing is read while Big
/// Picture is closed.
static ASKED: AtomicBool = AtomicBool::new(false);

/// The last status read (the first call starts the reads and answers with
/// an empty one).
pub fn get() -> Status {
    ASKED.store(true, Ordering::Relaxed);
    if !STARTED.swap(true, Ordering::Relaxed) {
        std::thread::Builder::new()
            .name("system-status".into())
            .spawn(run)
            .ok();
    }
    STATUS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// `HH:MM`, the local time.
pub fn clock() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}

fn run() {
    let mut minute = String::new();
    loop {
        if ASKED.swap(false, Ordering::Relaxed) {
            let status = hydra_system::status();
            let now = clock();
            let changed = {
                let mut stored = STATUS.lock().unwrap_or_else(|e| e.into_inner());
                let changed = stored.as_ref() != Some(&status);
                *stored = Some(status);
                changed
            };
            if changed || now != minute {
                minute = now;
                crate::ui_thread::invoke(|cx| {
                    if let Some(root) = crate::big_picture::root() {
                        root.update(cx, |_, cx| cx.notify());
                    }
                });
            }
        }
        std::thread::sleep(INTERVAL);
    }
}
