//! The handheld layout's collections: the player's own, kept on this
//! device (no account needed), and those that fill themselves.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use hydra_core::library::LibraryGame;
use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "handheldCollections";
/// The library tab of a collection is this and its id.
pub const TAB_PREFIX: &str = "shelf:";
/// The longest name.
pub const MAX_NAME: usize = 40;
const COVERS: usize = 3;

/// The ones that fill themselves: the id and the name in English.
pub const AUTOMATIC: [(&str, &str); 4] = [
    ("halfway", "Halfway through"),
    ("short", "Short ones"),
    ("fresh", "Not begun"),
    ("trophies", "Nearly 100 %"),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Own {
    id: String,
    name: String,
    /// The games' keys.
    games: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    own: Vec<Own>,
    /// The ones not on Home.
    hidden: Vec<String>,
}

static STORED: Mutex<Option<Stored>> = Mutex::new(None);
static VERSION: AtomicU64 = AtomicU64::new(0);

fn with<R>(f: impl FnOnce(&mut Stored) -> R) -> R {
    let mut slot = STORED.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(|| {
        crate::app::storage_get(STORAGE_KEY)
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }))
}

fn change<R>(f: impl FnOnce(&mut Stored) -> R) -> R {
    let (result, text) = with(|stored| {
        let result = f(stored);
        (result, serde_json::to_string(stored).unwrap_or_default())
    });
    crate::app::storage_set(STORAGE_KEY, &text);
    VERSION.fetch_add(1, Ordering::Relaxed);
    result
}

/// Changes with the collections.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

fn clean(name: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// A new collection, with `game` in it. `false`: it has no name. One with
/// the same name takes the game.
pub fn create(name: &str, game: Option<&str>) -> bool {
    let Some(name) = clean(name) else {
        return false;
    };
    change(|stored| {
        let at = stored
            .own
            .iter()
            .position(|own| own.name.to_lowercase() == name.to_lowercase())
            .unwrap_or_else(|| {
                // (never the id of one that was deleted)
                let id = format!("own-{}", chrono::Utc::now().timestamp_millis());
                stored.own.push(Own {
                    id,
                    name,
                    games: Vec::new(),
                });
                stored.own.len() - 1
            });
        let games = &mut stored.own[at].games;
        if let Some(game) = game
            && !games.iter().any(|key| key == game)
        {
            games.push(game.to_string());
        }
    });
    true
}

/// Puts the game in the collection, or takes it out.
pub fn toggle_game(id: &str, game: &str) {
    change(|stored| {
        if let Some(own) = stored.own.iter_mut().find(|own| own.id == id) {
            match own.games.iter().position(|key| key == game) {
                Some(at) => {
                    own.games.remove(at);
                }
                None => own.games.push(game.to_string()),
            }
        }
    });
}

/// Deletes one of the player's own (its games stay in the library).
pub fn delete(id: &str) {
    change(|stored| {
        stored.own.retain(|own| own.id != id);
        stored.hidden.retain(|hidden| hidden != id);
    });
}

/// Shows it on Home, or not.
pub fn toggle_shown(id: &str) {
    change(
        |stored| match stored.hidden.iter().position(|hidden| hidden == id) {
            Some(at) => {
                stored.hidden.remove(at);
            }
            None => stored.hidden.push(id.to_string()),
        },
    );
}

#[derive(Clone, Debug)]
pub struct Shelf {
    pub id: String,
    /// The player's name for it, or the one in English of an automatic one.
    pub name: String,
    pub own: bool,
    pub shown: bool,
    pub games: HashSet<String>,
    /// The first games' covers.
    pub covers: Vec<String>,
}

impl Shelf {
    pub fn label(&self) -> gpui::SharedString {
        if self.own {
            self.name.clone().into()
        } else {
            crate::app::tr_or(&format!("big_picture.shelf_{}", self.id), &self.name)
        }
    }
}

/// What a game is, for the collections that fill themselves.
#[derive(Clone, Copy, Debug, Default)]
struct Facts {
    installed: bool,
    completed: bool,
    played_hours: f64,
    days_since: Option<i64>,
    story_hours: Option<f64>,
    unlocked: f64,
    achievements: f64,
}

fn fits(shelf: &str, game: &Facts) -> bool {
    if game.completed {
        return false;
    }
    let past_the_end = game
        .story_hours
        .is_some_and(|story| game.played_hours >= story);
    match shelf {
        "halfway" => {
            game.played_hours >= 0.5 && !past_the_end && game.days_since.is_some_and(|d| d >= 7)
        }
        "short" => game.story_hours.is_some_and(|story| story <= 8.) && !past_the_end,
        "fresh" => game.installed && game.played_hours < 0.05,
        "trophies" => {
            game.achievements > 0.
                && game.unlocked < game.achievements
                && game.unlocked / game.achievements >= 0.7
        }
        _ => false,
    }
}

fn facts(game: &LibraryGame, story_hours: Option<f64>) -> Facts {
    Facts {
        installed: hydra_bp_data::library_page::is_playable(game),
        completed: game.flag("completed"),
        played_hours: game.displayed_play_time() / 3_600_000.,
        days_since: game
            .str("lastTimePlayed")
            .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
            .map(|date| (chrono::Utc::now() - date.with_timezone(&chrono::Utc)).num_days()),
        story_hours,
        unlocked: game.number("unlockedAchievementCount").unwrap_or(0.),
        achievements: game.number("achievementCount").unwrap_or(0.),
    }
}

/// How many games' length is asked for (a question to the service each).
const ASKED: usize = 60;

type By = (Rc<Vec<LibraryGame>>, u64, u64);

thread_local! {
    static LAST: std::cell::RefCell<Option<(By, Rc<Vec<Shelf>>)>> =
        const { std::cell::RefCell::new(None) };
}

/// Every collection with its games: the player's own first. An automatic one
/// without games is left out.
pub fn all() -> Rc<Vec<Shelf>> {
    use crate::big_picture::pages::home;
    let library = crate::big_picture::library::games();
    let by = (library.clone(), version(), home::story_version());
    let known = LAST.with(|last| {
        last.borrow().as_ref().and_then(|((games, v, s), shelves)| {
            (Rc::ptr_eq(games, &by.0) && *v == by.1 && *s == by.2).then(|| shelves.clone())
        })
    });
    if let Some(shelves) = known {
        return shelves;
    }
    let mut games: Vec<&LibraryGame> = library
        .iter()
        .filter(|game| !game.flag("isDeleted"))
        .collect();
    games.sort_by_key(|game| {
        (
            !hydra_bp_data::library_page::is_playable(game),
            std::cmp::Reverse(game.str("lastTimePlayed").map(str::to_string)),
        )
    });
    let stored = with(|stored| stored.clone());
    let short = !stored.hidden.iter().any(|id| id == "short");
    let facts: Vec<Facts> = games
        .iter()
        .enumerate()
        .map(|(index, game)| {
            let story = (short && index < ASKED)
                .then(|| home::story_hours(game.id()))
                .flatten();
            facts(game, story)
        })
        .collect();
    let shelf = |id: &str, name: &str, own: bool, picked: Vec<&LibraryGame>| Shelf {
        id: id.to_string(),
        name: name.to_string(),
        own,
        shown: !stored.hidden.iter().any(|hidden| hidden == id),
        covers: picked
            .iter()
            .filter_map(|game| hydra_bp_data::helpers::image::game_cover_image_source(&game.0))
            .take(COVERS)
            .collect(),
        games: picked.iter().map(|game| game.id().to_string()).collect(),
    };
    let mut shelves: Vec<Shelf> = stored
        .own
        .iter()
        .map(|own| {
            // in the order they were put in
            let picked = own
                .games
                .iter()
                .filter_map(|key| games.iter().find(|game| game.id() == key).copied())
                .collect();
            shelf(&own.id, &own.name, true, picked)
        })
        .collect();
    for (id, name) in AUTOMATIC {
        let picked: Vec<&LibraryGame> = games
            .iter()
            .zip(&facts)
            .filter(|(_, facts)| fits(id, facts))
            .map(|(game, _)| *game)
            .collect();
        let made = shelf(id, name, false, picked);
        // (one that is off stays in the list that turns it on)
        if !made.games.is_empty() || !made.shown {
            shelves.push(made);
        }
    }
    let shelves = Rc::new(shelves);
    // (what was asked for just now comes with a new version)
    LAST.with(|last| *last.borrow_mut() = Some((by, shelves.clone())));
    shelves
}

/// The collection a library tab shows.
pub fn of_tab(tab: &str) -> Option<Shelf> {
    let id = tab.strip_prefix(TAB_PREFIX)?;
    all().iter().find(|shelf| shelf.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_find_their_shelves() {
        let left = Facts {
            installed: true,
            played_hours: 5.,
            days_since: Some(30),
            story_hours: Some(20.),
            unlocked: 8.,
            achievements: 10.,
            ..Default::default()
        };
        let of = |game: &Facts| -> Vec<&str> {
            AUTOMATIC
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| fits(id, game))
                .collect()
        };
        assert_eq!(of(&left), ["halfway", "trophies"]);
        assert!(of(&Facts { completed: true, ..left }).is_empty());
        // played yesterday; past the story's end
        assert_eq!(of(&Facts { days_since: Some(1), ..left }), ["trophies"]);
        assert_eq!(of(&Facts { played_hours: 25., ..left }), ["trophies"]);
        let new = Facts {
            installed: true,
            story_hours: Some(6.),
            ..Default::default()
        };
        assert_eq!(of(&new), ["short", "fresh"]);
        assert_eq!(of(&Facts { installed: false, ..new }), ["short"]);
        assert_eq!(clean("  Para   el sofá "), Some("Para el sofá".into()));
        assert_eq!(clean("  "), None);
    }
}
