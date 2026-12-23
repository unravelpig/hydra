//! The finished downloads the player took off the downloads page: their
//! files and their games stay, only the list forgets them. A new download of
//! the same game shows again.

use std::cell::RefCell;
use std::collections::HashSet;

use hydra_core::library::LibraryGame;
use serde_json::Value;

const KEY: &str = "handheldClearedDownloads";

thread_local! {
    static CLEARED: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
}

/// A download, not its game: when it was asked for is part of it.
fn key(id: &str, timestamp: f64) -> String {
    format!("{id}|{timestamp:.0}")
}

fn key_of(game: &LibraryGame) -> Option<String> {
    let at = game.download()?.get("timestamp").and_then(Value::as_f64)?;
    Some(key(game.id(), at))
}

fn with<R>(f: impl FnOnce(&mut HashSet<String>) -> R) -> R {
    CLEARED.with(|cleared| {
        let mut slot = cleared.borrow_mut();
        f(slot.get_or_insert_with(|| {
            crate::app::storage_get(KEY)
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default()
        }))
    })
}

/// Off the list already.
pub fn is(game: &LibraryGame) -> bool {
    with(|cleared| !cleared.is_empty() && key_of(game).is_some_and(|key| cleared.contains(&key)))
}

/// It can go off the list: nothing of it is still under way.
pub fn can(game: &LibraryGame) -> bool {
    game.download()
        .and_then(|download| download.get("status"))
        .and_then(Value::as_str)
        == Some("complete")
        && key_of(game).is_some()
}

/// "Clear": the ones that need nothing else from the player.
pub fn done_with(game: &LibraryGame) -> bool {
    can(game) && hydra_bp_data::library_page::is_playable(game)
}

/// Takes `games` off the list. `all` are the finished downloads there are:
/// what was kept of others is forgotten.
pub fn clear<'a>(
    games: impl Iterator<Item = &'a LibraryGame>,
    all: impl Iterator<Item = &'a LibraryGame>,
) {
    let known: HashSet<String> = all.filter_map(key_of).collect();
    let text = with(|cleared| {
        cleared.retain(|key| known.contains(key));
        cleared.extend(games.filter_map(key_of));
        serde_json::to_string(cleared).unwrap_or_default()
    });
    crate::app::storage_set(KEY, &text);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_download_of_the_same_game_is_another() {
        assert_ne!(super::key("steam:1", 1000.), super::key("steam:1", 2000.));
        assert_eq!(super::key("steam:1", 1.7e12), "steam:1|1700000000000");
    }
}
