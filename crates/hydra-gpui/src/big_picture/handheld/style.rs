//! The player's own style (the handheld layout): the accent, the
//! background's tone, and Home's rows and their order.

use std::cell::RefCell;

use gpui::Rgba;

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

/// Home's rows under the last game, in their usual order.
pub const ROWS: [(&str, &str); 4] = [
    ("recent", "Continue Playing"),
    ("weekly", "Popular on Hydra"),
    ("trending", "Trending Right Now"),
    ("challenge", "Hard platinums"),
];

#[derive(Clone)]
struct Style {
    accent: &'static Tone,
    background: &'static Tone,
    /// Every row, in order, and whether it shows.
    rows: Vec<(&'static str, bool)>,
}

thread_local! {
    static STYLE: RefCell<Option<Style>> = const { RefCell::new(None) };
}

fn tone(list: &'static [Tone], id: Option<String>) -> &'static Tone {
    list.iter()
        .find(|(name, ..)| Some(*name) == id.as_deref())
        .unwrap_or(&list[0])
}

/// "weekly,-recent": the order, a hidden row with a dash; what the text
/// lacks (a row of a later version) comes last.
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
    for (id, _) in ROWS {
        if !rows.iter().any(|(row, _)| *row == id) {
            rows.push((id, true));
        }
    }
    rows
}

fn with<R>(f: impl FnOnce(&mut Style) -> R) -> R {
    STYLE.with(|style| {
        f(style.borrow_mut().get_or_insert_with(|| Style {
            accent: tone(&ACCENTS, crate::app::storage_get(ACCENT_KEY)),
            background: tone(&BACKGROUNDS, crate::app::storage_get(BACKGROUND_KEY)),
            rows: read_rows(&crate::app::storage_get(ROWS_KEY).unwrap_or_default()),
        }))
    })
}

fn color((r, g, b): (u8, u8, u8)) -> Rgba {
    crate::theme::rgba8(r, g, b, 1.)
}

pub fn accent() -> Rgba {
    with(|style| color(style.accent.2))
}

pub fn background_rgb() -> (u8, u8, u8) {
    with(|style| style.background.2)
}

pub fn accent_id() -> &'static str {
    with(|style| style.accent.0)
}

pub fn background_id() -> &'static str {
    with(|style| style.background.0)
}

pub fn rows() -> Vec<(&'static str, bool)> {
    with(|style| style.rows.clone())
}

pub fn set_accent(id: &str) {
    crate::app::storage_set(ACCENT_KEY, id);
    with(|style| style.accent = tone(&ACCENTS, Some(id.to_string())));
}

pub fn set_background(id: &str) {
    crate::app::storage_set(BACKGROUND_KEY, id);
    with(|style| style.background = tone(&BACKGROUNDS, Some(id.to_string())));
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
        assert_eq!(all, ["recent", "weekly", "trending", "challenge"]);
        let rows = read_rows("weekly,-recent,nothing,weekly");
        assert_eq!(rows[..2], [("weekly", true), ("recent", false)]);
        assert_eq!(rows.len(), ROWS.len());
    }
}
