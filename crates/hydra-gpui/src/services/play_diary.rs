//! The play diary: how long each game was played, day by day, measured
//! while it runs. The days before it began know what the library tells: the
//! day of each game's last session, and those its achievements were unlocked.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use hydra_core::library::LibraryGame;

const STORAGE_KEY: &str = "handheldPlayDiary";
const EVERY: Duration = Duration::from_secs(30);
/// Saved this often while a game runs.
const SAVE_EVERY: u32 = 10;

/// The minutes of each game, by day ("2026-12-23").
type Days = BTreeMap<String, BTreeMap<String, f64>>;

static DAYS: Mutex<Option<Days>> = Mutex::new(None);
/// Changes with the diary.
static VERSION: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut Days) -> R) -> R {
    let mut slot = DAYS.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(|| {
        // (HYDRA_DEV_PLAY_DIARY: the same text, to look at the page)
        std::env::var("HYDRA_DEV_PLAY_DIARY")
            .ok()
            .or_else(|| crate::app::storage_get(STORAGE_KEY))
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }))
}

pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

fn day_key(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

fn add(day: NaiveDate, key: &str, minutes: f64) {
    with(|days| {
        *days
            .entry(day_key(day))
            .or_default()
            .entry(key.to_string())
            .or_default() += minutes;
    });
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn save() {
    let text = with(|days| serde_json::to_string(days).unwrap_or_default());
    crate::app::storage_set(STORAGE_KEY, &text);
}

/// The minutes between two looks at a running game (`None`: the device
/// slept in between).
fn between(before: Instant, now: Instant) -> Option<f64> {
    let minutes = now.duration_since(before).as_secs_f64() / 60.;
    (minutes > 0. && minutes < 2.5).then_some(minutes)
}

/// A game runs: its time is noted until none does.
pub fn watch() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if !crate::big_picture::handheld::enabled() || WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("play-diary".into())
        .spawn(|| {
            let mut last: Option<(String, Instant)> = None;
            let mut looks = 0;
            loop {
                let key = super::games::running_keys().last().cloned();
                let now = Instant::now();
                if let Some((before_key, before)) = &last
                    && (key.is_none() || key.as_ref() == Some(before_key))
                    && let Some(minutes) = between(*before, now)
                {
                    add(Local::now().date_naive(), before_key, minutes);
                    looks += 1;
                    if looks % SAVE_EVERY == 0 {
                        save();
                    }
                }
                let Some(key) = key else { break };
                last = Some((key, now));
                std::thread::sleep(EVERY);
            }
            save();
            WATCHING.store(false, Ordering::SeqCst);
        });
    if spawned.is_err() {
        WATCHING.store(false, Ordering::SeqCst);
    }
}

/// A game on one day.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub key: String,
    pub title: String,
    pub cover: Option<String>,
    /// `None`: it was played, for how long is not known.
    pub minutes: Option<f64>,
    pub achievements: usize,
}

/// A month of the diary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Month {
    /// By day of the month: the most played first.
    pub days: BTreeMap<u32, Vec<Played>>,
}

impl Month {
    pub fn minutes(&self) -> f64 {
        self.days.values().flatten().filter_map(|p| p.minutes).sum()
    }

    pub fn achievements(&self) -> usize {
        self.days.values().flatten().map(|p| p.achievements).sum()
    }

    /// The month's games, the most played first, each with its whole time.
    pub fn games(&self) -> Vec<Played> {
        let mut games: Vec<Played> = Vec::new();
        for played in self.days.values().flatten() {
            match games.iter_mut().find(|g| g.key == played.key) {
                Some(game) => {
                    game.achievements += played.achievements;
                    game.minutes = match (game.minutes, played.minutes) {
                        (None, None) => None,
                        (a, b) => Some(a.unwrap_or(0.) + b.unwrap_or(0.)),
                    };
                }
                None => games.push(played.clone()),
            }
        }
        sort(&mut games);
        games
    }

    /// The longest run of days in a row.
    pub fn streak(&self) -> u32 {
        let (mut best, mut run, mut last) = (0, 0, 0);
        for &day in self.days.keys() {
            run = if day == last + 1 { run + 1 } else { 1 };
            last = day;
            best = best.max(run);
        }
        best
    }
}

fn sort(games: &mut [Played]) {
    games.sort_by(|a, b| {
        b.minutes
            .unwrap_or(0.)
            .total_cmp(&a.minutes.unwrap_or(0.))
            .then(b.achievements.cmp(&a.achievements))
    });
}

/// What is known of a game for the diary.
struct Known {
    key: String,
    title: String,
    cover: Option<String>,
    last_played: Option<NaiveDate>,
    unlocks: Vec<NaiveDate>,
}

/// `year`-`month` out of the diary and of what is known of the games.
fn month_of(days: &Days, known: &[Known], year: i32, month: u32) -> Month {
    let by_key: HashMap<&str, &Known> = known.iter().map(|k| (k.key.as_str(), k)).collect();
    let mut result = Month::default();
    let entry = |result: &mut Month, day: u32, game: &Known| -> usize {
        let list = result.days.entry(day).or_default();
        if let Some(at) = list.iter().position(|p| p.key == game.key) {
            return at;
        }
        list.push(Played {
            key: game.key.clone(),
            title: game.title.clone(),
            cover: game.cover.clone(),
            minutes: None,
            achievements: 0,
        });
        list.len() - 1
    };
    let prefix = format!("{year:04}-{month:02}-");
    for (date, games) in days.range(prefix.clone()..).take_while(|(d, _)| d.starts_with(&prefix)) {
        let Ok(date) = NaiveDate::parse_from_str(date, "%Y-%m-%d") else {
            continue;
        };
        for (key, minutes) in games {
            // (a minute: it was opened, not played; and a game that left
            // the library has no name to show)
            if *minutes >= 1.
                && let Some(game) = by_key.get(key.as_str())
            {
                let at = entry(&mut result, date.day(), game);
                if let Some(list) = result.days.get_mut(&date.day()) {
                    list[at].minutes = Some(*minutes);
                }
            }
        }
    }
    let here = |date: &NaiveDate| date.year() == year && date.month() == month;
    for game in known {
        for date in game.unlocks.iter().filter(|d| here(d)) {
            let at = entry(&mut result, date.day(), game);
            if let Some(list) = result.days.get_mut(&date.day()) {
                list[at].achievements += 1;
            }
        }
        if let Some(date) = game.last_played.filter(|d| here(d)) {
            entry(&mut result, date.day(), game);
        }
    }
    for list in result.days.values_mut() {
        sort(list);
    }
    result
}

/// The diary's month with the library's games.
pub fn month(library: &[LibraryGame], year: i32, month: u32) -> Month {
    let memory = hydra_core::achievement_store::memory();
    let local = |ms: i64| {
        Local
            .timestamp_millis_opt(ms)
            .single()
            .map(|at| at.date_naive())
    };
    let known: Vec<Known> = library
        .iter()
        .filter(|game| !game.flag("isDeleted"))
        .map(|game| Known {
            key: game.id().to_string(),
            title: game.title().to_string(),
            cover: hydra_bp_data::helpers::image::game_cover_image_source(&game.0),
            last_played: game
                .str("lastTimePlayed")
                .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
                .map(|date| date.with_timezone(&Local).date_naive()),
            unlocks: memory
                .unlocked(game.shop(), game.object_id())
                .iter()
                .filter(|unlock| unlock.unlock_time > 0)
                .filter_map(|unlock| local(unlock.unlock_time))
                .collect(),
        })
        .collect();
    with(|days| month_of(days, &known, year, month))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(key: &str, last: Option<(i32, u32, u32)>, unlocks: &[(i32, u32, u32)]) -> Known {
        let date = |(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        Known {
            key: key.into(),
            title: key.to_uppercase(),
            cover: None,
            last_played: last.map(date),
            unlocks: unlocks.iter().copied().map(date).collect(),
        }
    }

    #[test]
    fn a_month_joins_what_is_known() {
        let days: Days = serde_json::from_str(
            r#"{"2026-11-30":{"a":60},"2026-12-01":{"a":30,"b":90,"gone":50,"c":0.4},
                "2026-12-02":{"a":15},"2027-01-01":{"a":5}}"#,
        )
        .unwrap();
        let known = [
            game("a", Some((2026, 12, 2)), &[(2026, 12, 2), (2026, 12, 2), (2025, 12, 2)]),
            game("b", None, &[]),
            game("c", Some((2026, 12, 9)), &[]),
        ];
        let month = month_of(&days, &known, 2026, 12);
        assert_eq!(month.days.keys().copied().collect::<Vec<_>>(), [1, 2, 9]);
        let first: Vec<_> = month.days[&1].iter().map(|p| p.key.as_str()).collect();
        assert_eq!(first, ["b", "a"]);
        assert_eq!(month.days[&2][0].achievements, 2);
        assert_eq!(month.days[&9][0].minutes, None);
        assert_eq!(month.minutes(), 135.);
        assert_eq!(month.streak(), 2);
        let games = month.games();
        assert_eq!((games[0].key.as_str(), games[0].minutes), ("b", Some(90.)));
        assert_eq!((games[1].key.as_str(), games[1].minutes), ("a", Some(45.)));
    }

    #[test]
    fn the_time_asleep_does_not_count() {
        let now = Instant::now();
        assert!(between(now, now + Duration::from_secs(30)).is_some());
        assert!(between(now, now + Duration::from_secs(3600)).is_none());
    }
}
