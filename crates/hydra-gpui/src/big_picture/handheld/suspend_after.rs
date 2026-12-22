//! Suspend when the downloads are over: with the preference on, the device
//! goes to sleep a minute after the last download (and its extraction)
//! finishes. A download that starts in that minute, a running game or
//! turning the preference off cancels it, and while the player is using the
//! device it waits for a quiet minute. A download cancelled, paused or
//! failed is not one that finished. An installer that needs clicks is
//! not waited for: the device sleeps with the files ready.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::App;
use hydra_bp_data::toast::ToastOptions;
use serde_json::{Map, Value};

use crate::services::download_indicator::Phase;

pub const PREFERENCE_KEY: &str = "bigPictureSuspendAfterDownloads";

/// The time between the last download ending and the suspend.
const DELAY: Duration = Duration::from_secs(60);

/// Each change of plans takes a new number: a pending suspend runs only
/// while its number is still the last.
static PLAN: AtomicU64 = AtomicU64::new(0);

/// The preference.
pub fn wanted() -> bool {
    crate::app::preferences()
        .get(PREFERENCE_KEY)
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Stores the preference; turning it off cancels a pending suspend.
pub fn set(on: bool, cx: &mut App) {
    PLAN.fetch_add(1, Ordering::SeqCst);
    let mut patch = Map::new();
    patch.insert(PREFERENCE_KEY.into(), Value::Bool(on));
    crate::services::prefs::update(patch, cx);
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |_, cx| cx.notify());
    }
}

fn busy(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::Preparing | Phase::Downloading | Phase::Extracting
    )
}

/// The downloads' state changed (the header's indicator tells); `finished`:
/// the last download that ran is complete.
pub fn downloads_changed(previous: Phase, current: Phase, finished: bool, cx: &mut App) {
    if busy(current) {
        // something is downloading again
        PLAN.fetch_add(1, Ordering::SeqCst);
        return;
    }
    // over: nothing left active or queued
    if !(busy(previous) && current == Phase::Idle && finished) {
        return;
    }
    if !wanted()
        || !crate::big_picture::handheld::enabled()
        || crate::big_picture::root().is_none()
        || !crate::services::games::running_keys().is_empty()
    {
        return;
    }
    let plan = PLAN.fetch_add(1, Ordering::SeqCst) + 1;
    crate::big_picture::components::toast::show_warning(
        crate::app::tr_or(
            "big_picture.suspend_after_toast_title",
            "Downloads finished",
        )
        .to_string(),
        ToastOptions {
            message: Some(
                crate::app::tr_or(
                    "big_picture.suspend_after_toast_message",
                    "The device goes to sleep in one minute. Turn off \u{201c}Suspend when finished\u{201d} in Downloads to stay awake.",
                )
                .to_string(),
            ),
            duration: Some(15000),
            ..Default::default()
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let mut wait = DELAY;
        loop {
            cx.background_executor().timer(wait).await;
            let next = cx.update(|_| {
                if PLAN.load(Ordering::SeqCst) != plan
                    || !wanted()
                    || !crate::services::games::running_keys().is_empty()
                {
                    return None;
                }
                let quiet = crate::big_picture::nav::input::since_last_input();
                if quiet < DELAY {
                    // someone is there: a minute after their last press
                    return Some(DELAY - quiet);
                }
                crate::big_picture::layout::power_menu::suspend_now();
                None
            });
            match next {
                Some(next) => wait = next.max(Duration::from_secs(1)),
                None => break,
            }
        }
    })
    .detach();
}
