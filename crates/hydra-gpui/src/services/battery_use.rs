//! How much battery each game takes, learnt while they are played off the
//! charger, and how long the battery lasts with each.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "handheldBatteryUse";
const EVERY: Duration = Duration::from_secs(60);
/// Less than this says little about a game.
const ENOUGH_MINUTES: f64 = 15.;
const ENOUGH_PERCENT: f64 = 3.;
/// Old sessions weigh less: a game's settings and patches change.
const REMEMBERED_MINUTES: f64 = 600.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Use {
    pub minutes: f64,
    pub percent: f64,
}

impl Use {
    /// The battery an hour takes, once enough is known.
    pub fn per_hour(&self) -> Option<f64> {
        (self.minutes >= ENOUGH_MINUTES && self.percent >= ENOUGH_PERCENT)
            .then(|| self.percent / self.minutes * 60.)
    }

    /// The minutes `percent` of battery lasts.
    pub fn minutes_for(&self, percent: u8) -> Option<u32> {
        self.per_hour()
            .map(|rate| (f64::from(percent) / rate * 60.).round() as u32)
    }

    fn add(&mut self, minutes: f64, percent: f64) {
        self.minutes += minutes;
        self.percent += percent;
        if self.minutes > REMEMBERED_MINUTES {
            let keep = REMEMBERED_MINUTES / self.minutes;
            self.minutes *= keep;
            self.percent *= keep;
        }
    }
}

static USES: Mutex<Option<BTreeMap<String, Use>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut BTreeMap<String, Use>) -> R) -> R {
    let mut slot = USES.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(|| {
        // (HYDRA_DEV_BATTERY_USE: the same text, to look at the page)
        std::env::var("HYDRA_DEV_BATTERY_USE")
            .ok()
            .or_else(|| crate::app::storage_get(STORAGE_KEY))
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }))
}

pub fn of(key: &str) -> Option<Use> {
    with(|uses| uses.get(key).copied())
}

/// The games known well enough, the hungriest first.
pub fn all() -> Vec<(String, Use)> {
    let mut list: Vec<(String, Use)> = with(|uses| {
        uses.iter()
            .filter(|(_, u)| u.per_hour().is_some())
            .map(|(key, u)| (key.clone(), *u))
            .collect()
    });
    list.sort_by(|a, b| b.1.per_hour().partial_cmp(&a.1.per_hour()).unwrap_or(std::cmp::Ordering::Equal));
    list
}

/// Two readings of one session: what was used between them. `None` when
/// they don't tell (charging, asleep in between, the battery went up).
fn between(before: (Instant, u8), now: (Instant, u8)) -> Option<(f64, f64)> {
    let minutes = now.0.duration_since(before.0).as_secs_f64() / 60.;
    (minutes > 0. && minutes < 2.5 && now.1 <= before.1)
        .then(|| (minutes, f64::from(before.1 - now.1)))
}

/// A game runs: its use is measured until none does.
pub fn watch() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if !crate::big_picture::handheld::enabled() || WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("battery-use".into())
        .spawn(|| {
            let mut last: Option<(String, (Instant, u8))> = None;
            let mut unsaved = 0;
            loop {
                let running = super::games::running_keys();
                let Some(key) = running.last().cloned() else {
                    break;
                };
                let reading = hydra_system::status()
                    .battery
                    .filter(|battery| !battery.plugged)
                    .map(|battery| (Instant::now(), battery.percent));
                if let (Some((before_key, before)), Some(now)) = (&last, reading)
                    && *before_key == key
                    && let Some((minutes, percent)) = between(*before, now)
                {
                    with(|uses| uses.entry(key.clone()).or_default().add(minutes, percent));
                    unsaved += 1;
                }
                last = reading.map(|now| (key, now));
                if unsaved >= 5 {
                    unsaved = 0;
                    save();
                }
                std::thread::sleep(EVERY);
            }
            if unsaved > 0 {
                save();
            }
            WATCHING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        WATCHING.store(false, Ordering::SeqCst);
    }
}

fn save() {
    let text = with(|uses| serde_json::to_string(uses).unwrap_or_default());
    crate::app::storage_set(STORAGE_KEY, &text);
}

/// "2 h 10 min".
pub fn time_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) if m < 5 => format!("{h} h"),
        (h, m) => format!("{h} h {:02} min", m / 5 * 5),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_only_from_what_tells() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(between((start, 80), (after(60), 79)), Some((1., 1.)));
        // asleep in between, or charged
        assert_eq!(between((start, 80), (after(3600), 78)), None);
        assert_eq!(between((start, 80), (after(60), 82)), None);
    }

    #[test]
    fn says_how_long_the_battery_lasts() {
        let mut game = Use::default();
        game.add(10., 8.);
        assert_eq!(game.per_hour(), None);
        game.add(20., 12.);
        assert_eq!(game.per_hour(), Some(40.));
        assert_eq!(game.minutes_for(100), Some(150));
        assert_eq!(time_label(150), "2 h 30 min");
        for _ in 0..100 {
            game.add(30., 30.);
        }
        assert!(game.minutes <= REMEMBERED_MINUTES + 0.01);
        assert!(game.per_hour().unwrap() > 58.);
    }
}
