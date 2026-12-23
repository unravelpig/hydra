//! What the games take on the disk: the installed ones and what their
//! downloads left, the largest first, with a way to remove each.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hydra_core::library::LibraryGame;
use serde_json::Value;

/// How an entry goes away.
#[derive(Clone, Debug, PartialEq)]
pub enum Removal {
    /// The game's own uninstaller.
    Uninstaller(PathBuf),
    /// Hydra's folder of the download.
    Files,
    /// Only from its page: Hydra did not put it there.
    None,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub key: String,
    pub title: String,
    pub bytes: u64,
    /// What the download left, not the installed game.
    pub download: bool,
    /// The game is installed (its download is not all there is of it).
    pub installed: bool,
    pub last_played: Option<String>,
    pub removal: Removal,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    /// `None`: not measured yet.
    pub entries: Option<Vec<Entry>>,
    pub measuring: bool,
    /// The disk, as it was then.
    pub disk: Option<hydra_system::Disk>,
}

static STATE: Mutex<State> = Mutex::new(State {
    entries: None,
    measuring: false,
    disk: None,
});
static STALE: AtomicBool = AtomicBool::new(true);
/// How many games the library had then.
static MEASURED: AtomicUsize = AtomicUsize::new(0);

pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The disk changed: it is measured again when the page shows.
pub fn stale() {
    STALE.store(true, Ordering::Relaxed);
}

/// The uninstaller a repack or an installer leaves in the game's folder.
fn uninstaller(root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    let name = name.to_lowercase();
                    name.starts_with("unins") && name.ends_with(".exe")
                })
        })
}

/// Hydra's folder of a game's finished download (one under way is the
/// downloads page's).
fn download_folder(game: &LibraryGame) -> Option<PathBuf> {
    let download = game.download()?;
    if !matches!(
        download.get("status").and_then(Value::as_str),
        Some("complete" | "seeding")
    ) {
        return None;
    }
    let text = |key: &str| {
        download
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    // (never the downloads folder itself, or one outside it)
    let name = Path::new(text("folderName")?);
    if !name
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let folder = Path::new(text("downloadPath")?).join(name);
    folder.exists().then_some(folder)
}

fn measure(games: &[LibraryGame]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for game in games.iter().filter(|game| !game.flag("isDeleted")) {
        let download = download_folder(game);
        let root = game
            .str("executablePath")
            .filter(|path| !path.is_empty() && Path::new(path).exists())
            .and_then(hydra_cloud_save::game_root::find_game_root_from_exe)
            .map(PathBuf::from);
        let entry = |bytes, download, removal| Entry {
            key: game.id().to_string(),
            title: game.title().to_string(),
            bytes,
            download,
            installed: root.is_some(),
            last_played: game.str("lastTimePlayed").map(str::to_string),
            removal,
        };
        // a game that runs from its download's folder is one thing
        let inside = match (&root, &download) {
            (Some(root), Some(folder)) => root.starts_with(folder),
            _ => false,
        };
        // (one the player keeps inside the game's folder goes with it)
        let download = download.filter(|folder| {
            !root.as_ref().is_some_and(|root| folder.starts_with(root))
                || inside
        });
        if let Some(root) = &root
            && seen.insert(root.clone())
        {
            // (what goes away is the download's folder)
            let counted = download.as_ref().filter(|_| inside).unwrap_or(root);
            let bytes = hydra_downloads::extraction::directory_size(counted);
            let removal = match uninstaller(root) {
                Some(path) => Removal::Uninstaller(path),
                None if inside => Removal::Files,
                None => Removal::None,
            };
            entries.push(entry(bytes, false, removal));
        }
        if let Some(folder) = &download
            && !inside
            && seen.insert(folder.clone())
        {
            let bytes = hydra_downloads::extraction::directory_size(folder);
            entries.push(entry(bytes, true, Removal::Files));
        }
    }
    entries.retain(|entry| entry.bytes > 0);
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    entries
}

/// What deleting `game`'s finished download takes away: the download that
/// installed it, or the game itself when it runs from there. On a worker.
pub fn of_download(game: &LibraryGame) -> Option<Entry> {
    let mut entries = measure(std::slice::from_ref(game));
    let at = entries
        .iter()
        .position(|entry| entry.download)
        .or_else(|| entries.iter().position(|entry| entry.removal != Removal::None))?;
    Some(entries.swap_remove(at))
}

/// Games made up from the library, to look at the page (`HYDRA_SYSTEM_DEMO`).
fn demo(games: &[LibraryGame]) -> Option<Vec<Entry>> {
    std::env::var("HYDRA_SYSTEM_DEMO").ok().filter(|v| v == "1")?;
    Some(
        games
            .iter()
            .take(7)
            .zip([148u64, 121, 96, 64, 41, 12, 3])
            .map(|(game, gb)| Entry {
                key: game.id().to_string(),
                title: game.title().to_string(),
                bytes: gb << 30,
                download: gb == 64,
                installed: gb != 41,
                last_played: game.str("lastTimePlayed").map(str::to_string),
                removal: if gb == 121 { Removal::None } else { Removal::Files },
            })
            .collect(),
    )
}

/// Measures the games in the background, when something changed.
pub fn refresh() {
    let games = crate::big_picture::library::games();
    // (the library may still be loading)
    if games.is_empty() {
        return;
    }
    let count = games.len();
    let same = MEASURED.swap(count, Ordering::Relaxed) == count;
    if !STALE.swap(false, Ordering::Relaxed) && same {
        return;
    }
    let games = games.to_vec();
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.measuring {
            STALE.store(true, Ordering::Relaxed);
            return;
        }
        state.measuring = true;
    }
    if let Some(entries) = demo(&games) {
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = State {
            entries: Some(entries),
            measuring: false,
            disk: hydra_system::system_disk(),
        };
        return;
    }
    std::thread::spawn(move || {
        let entries = measure(&games);
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = State {
            entries: Some(entries),
            measuring: false,
            disk: hydra_system::system_disk(),
        };
        super::setup_file::redraw();
    });
}

/// What a download of `size` bytes leaves of `free`: `None` when it fits
/// with the room a disk needs.
pub fn missing(size: u64, free: u64) -> Option<u64> {
    let needed = size + hydra_core::repacks::MINIMUM_FREE_DISK_SPACE_BYTES;
    (needed > free).then(|| needed - free)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_download_that_does_not_fit() {
        let gb = 1u64 << 30;
        assert_eq!(super::missing(20 * gb, 50 * gb), None);
        assert_eq!(super::missing(50 * gb, 50 * gb), Some(gb / 2));
    }
}
