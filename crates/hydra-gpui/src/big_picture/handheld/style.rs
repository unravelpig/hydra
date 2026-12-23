//! The player's own style (the handheld layout): the accent, the
//! background's tone, and Home's rows and their order.

use std::cell::RefCell;

use gpui::Rgba;

use super::looks::{self, Look};

const LOOK_KEY: &str = "handheldLook";
const ACCENT_KEY: &str = "handheldAccent";
const BACKGROUND_KEY: &str = "handheldBackground";
const ROWS_KEY: &str = "handheldHomeRows";

/// A tone: its id, its name in English and its colour.
pub type Tone = (&'static str, &'static str, (u8, u8, u8));

pub const ACCENTS: [Tone; 7] = [
    ("teal", "Teal", (45, 212, 191)),
    ("blue", "Blue", (96, 165, 250)),
    ("violet", "Violet", (167, 139, 250)),
    ("pink", "Pink", (244, 114, 182)),
    ("red", "Red", (248, 113, 113)),
    ("orange", "Orange", (251, 146, 60)),
    ("green", "Green", (74, 222, 128)),
];

pub const BACKGROUNDS: [Tone; 6] = [
    ("black", "Black", (8, 8, 8)),
    ("graphite", "Graphite", (23, 24, 28)),
    ("night", "Night blue", (9, 15, 30)),
    ("plum", "Plum", (24, 11, 29)),
    ("forest", "Forest", (8, 22, 17)),
    ("wine", "Wine", (29, 10, 14)),
];

/// The tone the look brings.
pub const OF_LOOK: &str = "look";

/// Home's rows under the last game, in their usual order.
pub const ROWS: [(&str, &str); 5] = [
    ("recent", "Continue Playing"),
    ("collections", "Collections"),
    ("weekly", "Popular on Hydra"),
    ("trending", "Trending Right Now"),
    ("challenge", "Hard platinums"),
];

#[derive(Clone)]
struct Style {
    look: &'static Look,
    /// `None`: the look's own.
    accent: Option<&'static Tone>,
    background: Option<&'static Tone>,
    /// Every row, in order, and whether it shows.
    rows: Vec<(&'static str, bool)>,
}

thread_local! {
    static STYLE: RefCell<Option<Style>> = const { RefCell::new(None) };
}

fn tone(list: &'static [Tone], id: Option<&str>) -> Option<&'static Tone> {
    list.iter().find(|(name, ..)| Some(*name) == id)
}

/// "weekly,-recent": the order, a hidden row with a dash; what the text
/// lacks (a row of a later version) goes where it usually is.
fn read_rows(text: &str) -> Vec<(&'static str, bool)> {
    let known = |name: &str| ROWS.iter().map(|(id, _)| *id).find(|id| *id == name);
    let mut rows: Vec<(&'static str, bool)> = Vec::new();
    for part in text.split(',') {
        let (name, shown) = match part.strip_prefix('-') {
            Some(name) => (name, false),
            None => (part, true),
        };
        if let Some(id) = known(name)
            && !rows.iter().any(|(row, _)| *row == id)
        {
            rows.push((id, shown));
        }
    }
    // (each after the one it usually follows)
    for (index, (id, _)) in ROWS.iter().enumerate() {
        if !rows.iter().any(|(row, _)| row == id) {
            let before = index.checked_sub(1).map(|index| ROWS[index].0);
            let at = rows
                .iter()
                .position(|(row, _)| Some(*row) == before)
                .map_or(0, |at| at + 1);
            rows.insert(at, (id, true));
        }
    }
    rows
}

fn with<R>(f: impl FnOnce(&mut Style) -> R) -> R {
    STYLE.with(|style| {
        f(style.borrow_mut().get_or_insert_with(|| {
            let get = |key| crate::app::storage_get(key);
            let look = looks::find(get(LOOK_KEY).as_deref());
            looks::set_used(look);
            Style {
                look,
                accent: tone(&ACCENTS, get(ACCENT_KEY).as_deref()),
                background: tone(&BACKGROUNDS, get(BACKGROUND_KEY).as_deref()),
                rows: read_rows(&get(ROWS_KEY).unwrap_or_default()),
            }
        }))
    })
}

fn color((r, g, b): (u8, u8, u8)) -> Rgba {
    crate::theme::rgba8(r, g, b, 1.)
}

pub fn accent() -> Rgba {
    with(|style| color(style.accent.map_or(style.look.accent, |tone| tone.2)))
}

pub fn background_rgb() -> (u8, u8, u8) {
    with(|style| style.background.map_or(style.look.background, |tone| tone.2))
}

pub fn accent_id() -> &'static str {
    with(|style| style.accent.map_or(OF_LOOK, |tone| tone.0))
}

pub fn background_id() -> &'static str {
    with(|style| style.background.map_or(OF_LOOK, |tone| tone.0))
}

/// Reads the style: before the first frame draws.
pub fn load() {
    with(|_| {});
}

pub fn look() -> &'static Look {
    with(|style| style.look)
}

/// A look brings its own tones: the ones chosen apart go.
pub fn set_look(look: &'static Look) {
    crate::app::storage_set(LOOK_KEY, look.id);
    set_accent(OF_LOOK);
    set_background(OF_LOOK);
    with(|style| style.look = look);
    looks::set_used(look);
}

pub fn rows() -> Vec<(&'static str, bool)> {
    with(|style| style.rows.clone())
}

pub fn set_accent(id: &str) {
    crate::app::storage_set(ACCENT_KEY, id);
    with(|style| style.accent = tone(&ACCENTS, Some(id)));
}

pub fn set_background(id: &str) {
    crate::app::storage_set(BACKGROUND_KEY, id);
    with(|style| style.background = tone(&BACKGROUNDS, Some(id)));
}

fn save_rows(rows: Vec<(&'static str, bool)>) {
    let text: Vec<String> = rows
        .iter()
        .map(|(id, shown)| format!("{}{id}", if *shown { "" } else { "-" }))
        .collect();
    crate::app::storage_set(ROWS_KEY, &text.join(","));
    with(|style| style.rows = rows);
}

/// `id` one place up (-1) or down (1).
pub fn move_row(id: &str, by: isize) {
    let mut rows = rows();
    let Some(from) = rows.iter().position(|(row, _)| *row == id) else {
        return;
    };
    let to = from as isize + by;
    if to < 0 || to as usize >= rows.len() {
        return;
    }
    rows.swap(from, to as usize);
    save_rows(rows);
}

pub fn toggle_row(id: &str) {
    let mut rows = rows();
    if let Some(row) = rows.iter_mut().find(|(row, _)| *row == id) {
        row.1 = !row.1;
    }
    save_rows(rows);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_from_their_text() {
        let all: Vec<&str> = read_rows("").iter().map(|(id, _)| *id).collect();
        assert_eq!(all, ["recent", "collections", "weekly", "trending", "challenge"]);
        let rows = read_rows("weekly,-recent,nothing,weekly");
        let at = |id: &str| rows.iter().position(|(row, _)| *row == id);
        assert_eq!(rows[0], ("weekly", true));
        assert!(rows.contains(&("recent", false)));
        assert_eq!(rows.len(), ROWS.len());
        // a row that the text doesn't know goes after its usual neighbour
        assert_eq!(at("collections"), at("recent").map(|at| at + 1));
        let from_before = read_rows("weekly,recent,trending,challenge");
        assert_eq!(from_before[2], ("collections", true));
    }
}
