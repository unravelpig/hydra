//! The player's note on each game: where they were, what they had left.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

const STORAGE_KEY: &str = "handheldGameNotes";
/// The longest note.
pub const MAX: usize = 180;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    /// Milliseconds since the epoch.
    pub at: i64,
}

type Notes = BTreeMap<String, Note>;

static NOTES: Mutex<Option<Notes>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Notes) -> R) -> R {
    let mut slot = NOTES.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(|| {
        crate::app::storage_get(STORAGE_KEY)
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }))
}

pub fn of(key: &str) -> Option<Note> {
    with(|notes| notes.get(key).cloned())
}

/// `text` on one line, no longer than [`MAX`] (`None`: nothing written).
fn clean(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let line: String = line.chars().take(MAX).collect();
    (!line.is_empty()).then_some(line)
}

/// Keeps the note; an empty one takes it away.
pub fn set(key: &str, text: &str) {
    let saved = with(|notes| {
        match clean(text) {
            Some(text) => {
                let at = chrono::Utc::now().timestamp_millis();
                notes.insert(key.to_string(), Note { text, at });
            }
            None => {
                notes.remove(key);
            }
        }
        serde_json::to_string(notes).unwrap_or_default()
    });
    crate::app::storage_set(STORAGE_KEY, &saved);
}

/// The days since the note was written.
pub fn age_days(note: &Note) -> i64 {
    (chrono::Utc::now().timestamp_millis() - note.at).max(0) / 86_400_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_one_short_line() {
        assert_eq!(clean("  voy por\n el   castillo "), Some("voy por el castillo".into()));
        assert_eq!(clean(" \n "), None);
        assert_eq!(clean(&"ñ".repeat(400)).unwrap().chars().count(), MAX);
    }
}
