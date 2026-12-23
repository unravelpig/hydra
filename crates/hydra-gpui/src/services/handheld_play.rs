//! The game behind Hydra on a handheld: which one runs, going back to it,
//! and finding it again when the device wakes up.

use std::sync::Mutex;
use std::time::Duration;

use gpui::App;
use hydra_core::library::LibraryGame;

/// The game that was in front when the device went to sleep.
static ASLEEP_IN: Mutex<Option<String>> = Mutex::new(None);

/// The library game that runs now (the last one, when several do).
pub fn running() -> Option<LibraryGame> {
    let ids = super::games::running_keys();
    let ids = if ids.is_empty() {
        // HYDRA_DEV_RUNNING_GAME: shown as running
        std::env::var("HYDRA_DEV_RUNNING_GAME").into_iter().collect()
    } else {
        ids
    };
    let games = crate::big_picture::library::games();
    ids.iter()
        .rev()
        .find_map(|id| games.iter().find(|game| game.id() == id).cloned())
}

fn executable(game: &LibraryGame) -> Option<String> {
    game.str("executablePath")
        .filter(|path| !path.is_empty())
        .map(str::to_string)
}

/// Brings the running game back to the front.
pub fn go_back(cx: &mut App) {
    let Some(game) = running() else { return };
    let Some(path) = executable(&game) else {
        return;
    };
    let title = game.title().to_string();
    crate::ui_thread::spawn(
        "back-to-game",
        move || {
            // a game that has just started may have no window yet
            (0..6).any(|attempt| {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(350));
                }
                hydra_system::program_window::bring_to_front(&path)
            })
        },
        move |found, cx| {
            log::info!("handheld: back to the game: {found}");
            if !found {
                crate::big_picture::components::toast::show_warning(
                    crate::app::tr_or(
                        "big_picture.game_no_window",
                        "{{game}} has no window to go back to",
                    )
                    .replace("{{game}}", &title),
                    Default::default(),
                    cx,
                );
            }
        },
    );
    let _ = cx;
}

/// The device goes to sleep: the game in front is remembered. (Quick: the
/// system waits.)
pub fn on_suspend() {
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    let keys = super::games::running_keys();
    if keys.is_empty() {
        return;
    }
    let db = crate::app::db();
    let path = keys.iter().rev().find_map(|key| {
        let game: serde_json::Value = db.get_in(hydra_db::keys::GAMES, key)?;
        let path = game.get("executablePath")?.as_str()?.to_string();
        hydra_system::program_window::in_front(&path).then_some(path)
    });
    log::info!("handheld: asleep in a game: {}", path.is_some());
    *ASLEEP_IN.lock().unwrap_or_else(|e| e.into_inner()) = path;
}

/// The device woke up: the game that was in front goes back there if Hydra
/// took its place, and what the sleep broke is asked for again.
pub fn on_resume() {
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    crate::ui_thread::invoke(|cx| {
        crate::big_picture::retry_pictures();
        crate::big_picture::library::reload(cx);
        super::system_status::wake();
        if let Some(root) = crate::big_picture::root() {
            root.update(cx, |_, cx| cx.notify());
        }
    });
    let Some(path) = ASLEEP_IN.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    // the lock screen comes first, for as long as the player takes
    for _ in 0..240 {
        std::thread::sleep(Duration::from_millis(500));
        if super::games::running_keys().is_empty()
            || hydra_system::program_window::in_front(&path)
        {
            return;
        }
        if hydra_system::program_window::own_in_front() {
            let back = hydra_system::program_window::bring_to_front(&path);
            log::info!("handheld: awake, back to the game: {back}");
            return;
        }
    }
}
