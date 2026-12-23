//! A profile for each game (the handheld layout): the screen's resolution.
//! It is set when the game starts and goes back when it ends.

use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "handheldGameProfiles";
/// A launch that never becomes a running game.
const LAUNCH_WAIT: Duration = Duration::from_secs(180);
/// A game whose launcher ends before the game itself shows.
const GRACE: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub size: Option<(u32, u32)>,
}

impl Profile {
    pub fn is_empty(&self) -> bool {
        *self == Profile::default()
    }
}

static PROFILES: Mutex<Option<BTreeMap<String, Profile>>> = Mutex::new(None);

fn with_profiles<R>(f: impl FnOnce(&mut BTreeMap<String, Profile>) -> R) -> R {
    let mut slot = PROFILES.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(|| {
        // (HYDRA_DEV_GAME_PROFILES: the same text, to try them)
        std::env::var("HYDRA_DEV_GAME_PROFILES")
            .ok()
            .or_else(|| crate::app::storage_get(STORAGE_KEY))
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }))
}

pub fn get(key: &str) -> Profile {
    with_profiles(|profiles| profiles.get(key).copied().unwrap_or_default())
}

/// Saves a game's profile (it counts at once when the game runs).
pub fn change(key: &str, change: impl FnOnce(&mut Profile)) {
    let text = with_profiles(|profiles| {
        let mut profile = profiles.get(key).copied().unwrap_or_default();
        change(&mut profile);
        if profile.is_empty() {
            profiles.remove(key);
        } else {
            profiles.insert(key.to_string(), profile);
        }
        serde_json::to_string(profiles).unwrap_or_default()
    });
    crate::app::storage_set(STORAGE_KEY, &text);
    if super::games::is_running_now(key) {
        send(Event::Changed(key.to_string()));
    }
}

enum Event {
    /// The player pressed Play.
    Launching(String),
    /// The games that run now.
    Running(HashSet<String>),
    Changed(String),
}

fn send(event: Event) {
    static WORKER: OnceLock<Mutex<Sender<Event>>> = OnceLock::new();
    let sender = WORKER.get_or_init(|| {
        let (sender, receiver) = channel();
        let _ = std::thread::Builder::new()
            .name("game-profile".into())
            .spawn(move || {
                let mut worker = Worker::default();
                loop {
                    let event = if worker.active.is_some() {
                        match receiver.recv_timeout(Duration::from_secs(1)) {
                            Ok(event) => Some(event),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    } else {
                        match receiver.recv() {
                            Ok(event) => Some(event),
                            Err(_) => return,
                        }
                    };
                    worker.step(event);
                }
            });
        Mutex::new(sender)
    });
    let _ = sender.lock().unwrap_or_else(|e| e.into_inner()).send(event);
}

pub fn launching(key: &str) {
    if crate::big_picture::handheld::enabled() && !get(key).is_empty() {
        send(Event::Launching(key.to_string()));
    }
}

pub fn running(ids: &HashSet<String>) {
    static USED: OnceLock<()> = OnceLock::new();
    if USED.get().is_none() {
        if !crate::big_picture::handheld::enabled() || with_profiles(|p| p.is_empty()) {
            return;
        }
        let _ = USED.set(());
    }
    send(Event::Running(ids.clone()));
}

struct Active {
    key: String,
    since: Instant,
    /// The game was seen running.
    seen: bool,
    gone: Option<Instant>,
    sized: bool,
}

#[derive(Default)]
struct Worker {
    active: Option<Active>,
}

impl Worker {
    fn step(&mut self, event: Option<Event>) {
        match event {
            Some(Event::Launching(key)) => self.enter(key, false),
            Some(Event::Changed(key)) => {
                self.leave();
                self.enter(key, true);
            }
            Some(Event::Running(ids)) => {
                if let Some(active) = &mut self.active {
                    if ids.contains(&active.key) {
                        if !active.seen {
                            active.seen = true;
                        }
                        active.gone = None;
                        return;
                    }
                    if active.seen && active.gone.is_none() {
                        active.gone = Some(Instant::now());
                    }
                    // another game with a profile runs now
                    if active.gone.is_none() || !ids.iter().any(|id| !get(id).is_empty()) {
                        return;
                    }
                    self.leave();
                }
                if let Some(key) = ids.into_iter().find(|id| !get(id).is_empty()) {
                    self.enter(key, true);
                }
            }
            None => {}
        }
        let Some(active) = &mut self.active else {
            return;
        };
        let over = match active.gone {
            Some(at) => at.elapsed() > GRACE,
            None => !active.seen && active.since.elapsed() > LAUNCH_WAIT,
        };
        if over {
            self.leave();
        }
    }

    fn enter(&mut self, key: String, seen: bool) {
        if self.active.as_ref().is_some_and(|a| a.key == key) {
            return;
        }
        self.leave();
        let profile = get(&key);
        if profile.is_empty() {
            return;
        }
        log::info!("game profile: {key}: {profile:?}");
        let mut active = Active {
            key,
            since: Instant::now(),
            seen,
            gone: None,
            sized: false,
        };
        if let Some((width, height)) = profile.size {
            match hydra_system::display::set(width, height) {
                Ok(()) => active.sized = true,
                Err(error) => {
                    log::warn!("game profile: {error}");
                    tell(
                        "profile_size_failed",
                        "This screen does not take the resolution of the game's profile",
                    );
                }
            }
        }
        self.active = Some(active);
    }

    /// The game ended: everything as it was.
    fn leave(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        log::info!("game profile: {} ended", active.key);
        if active.sized
            && let Err(error) = hydra_system::display::restore()
        {
            log::warn!("game profile: {error}");
        }
    }
}

fn tell(key: &'static str, default: &'static str) {
    crate::ui_thread::invoke(move |cx| {
        crate::big_picture::components::toast::show_warning(
            crate::app::tr_or(&format!("big_picture.{key}"), default).to_string(),
            Default::default(),
            cx,
        );
    });
}
