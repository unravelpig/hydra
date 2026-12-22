//! Windows' own updates inside Hydra: what is waiting, and its download and
//! installation, through the Windows Update Agent every Windows has. The
//! search needs no permission; the installation runs in an elevated
//! PowerShell of its own that notes how it goes in a file.
//!
//! The optional ones (previews, and drivers Windows would not install by
//! itself, often older than the maker's) are counted but left to Windows'
//! page.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::setup_file::redraw;

/// The time before Windows is asked again.
const FRESH: Duration = Duration::from_secs(2 * 3600);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Work {
    #[default]
    None,
    Checking,
    /// The permission's prompt, then the first note.
    Starting,
    /// "download" or "install", which one, of how many.
    Running {
        installing: bool,
        index: usize,
        count: usize,
    },
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub available: bool,
    pub waiting: Vec<String>,
    pub optional: usize,
    pub restart: bool,
    pub known: bool,
    pub failed: bool,
    pub work: Work,
    checked: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn state() -> State {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

fn update(change: impl FnOnce(&mut State)) {
    change(
        STATE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(Default::default),
    );
    redraw();
}

#[derive(Default, Debug, PartialEq)]
struct Found {
    waiting: Vec<String>,
    optional: usize,
    restart: bool,
}

/// The search's lines: `R` (a restart is due), `O` an optional update, `U
/// <title>` one that waits.
fn parse(text: &str) -> Found {
    let mut found = Found::default();
    for line in text.lines().map(str::trim) {
        match line.split_once(' ').unwrap_or((line, "")) {
            ("R", _) => found.restart = true,
            ("O", _) => found.optional += 1,
            ("U", title) if !title.is_empty() => found.waiting.push(title.to_string()),
            _ => {}
        }
    }
    found
}

/// How the installation goes: `download 1 3`, `install 2 3`, `done`,
/// `restart`, `error <text>`.
fn parse_note(note: &str) -> Option<Work> {
    let mut words = note.split_whitespace();
    let installing = match words.next()? {
        "download" => false,
        "install" => true,
        _ => return None,
    };
    Some(Work::Running {
        installing,
        index: words.next()?.parse().ok()?,
        count: words.next()?.parse().ok()?,
    })
}

/// Asks Windows for what is waiting (`now`: also when it was just asked).
pub fn check(now: bool) {
    {
        let state = state();
        let fresh = state.checked.is_some_and(|at| at.elapsed() < FRESH);
        if state.work != Work::None || (fresh && !now) {
            return;
        }
    }
    if !cfg!(windows) && std::env::var("HYDRA_DEV_WINDOWS_UPDATES").is_err() {
        return;
    }
    update(|state| {
        state.available = true;
        state.work = Work::Checking;
        state.failed = false;
        state.checked = Some(Instant::now());
    });
    std::thread::spawn(|| {
        let found = search();
        update(|state| {
            state.work = Work::None;
            match found {
                Ok(found) => {
                    state.known = true;
                    state.waiting = found.waiting;
                    state.optional = found.optional;
                    state.restart = found.restart;
                }
                Err(error) => {
                    log::warn!("Windows Update: {error}");
                    state.failed = true;
                    state.checked = None;
                }
            }
        });
    });
}

#[cfg(windows)]
fn search() -> Result<Found, String> {
    let output = super::setup_file::powershell(
        "$ErrorActionPreference = 'Stop'; \
         if ((New-Object -ComObject Microsoft.Update.SystemInfo).RebootRequired) { 'R' }; \
         $found = (New-Object -ComObject Microsoft.Update.Session).CreateUpdateSearcher().Search('IsInstalled=0 and IsHidden=0'); \
         foreach ($u in $found.Updates) { if ($u.BrowseOnly) { 'O' } else { 'U ' + $u.Title } }",
    )
    .output()
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

/// HYDRA_DEV_WINDOWS_UPDATES=<the search's lines>.
#[cfg(not(windows))]
fn search() -> Result<Found, String> {
    Ok(parse(
        &std::env::var("HYDRA_DEV_WINDOWS_UPDATES").unwrap_or_default(),
    ))
}

/// Downloads and installs what is waiting.
pub fn install() {
    let state = state();
    if state.work != Work::None || state.waiting.is_empty() {
        return;
    }
    if hydra_core::test_mode::block("Windows updates") {
        return;
    }
    update(|state| {
        state.work = Work::Starting;
        state.failed = false;
    });
    std::thread::spawn(|| {
        let result = run();
        if let Err(error) = &result {
            log::error!("Windows Update: {error}");
        }
        update(|state| {
            state.work = Work::None;
            state.failed = result.is_err();
            state.checked = None;
        });
        // what is left, and whether a restart is due
        if result.is_ok() {
            check(true);
        }
    });
}

#[cfg(windows)]
const INSTALL: &str = r#"
$ErrorActionPreference = 'Stop'
$note = '%NOTE%'
function Note($text) { [IO.File]::WriteAllText($note, $text) }
try {
  $session = New-Object -ComObject Microsoft.Update.Session
  $found = @($session.CreateUpdateSearcher().Search('IsInstalled=0 and IsHidden=0').Updates | Where-Object { -not $_.BrowseOnly })
  $n = $found.Count; $i = 0; $restart = $false
  foreach ($u in $found) {
    $i++
    if (-not $u.EulaAccepted) { $u.AcceptEula() }
    $one = New-Object -ComObject Microsoft.Update.UpdateColl
    [void]$one.Add($u)
    Note "download $i $n"
    $d = $session.CreateUpdateDownloader(); $d.Updates = $one; [void]$d.Download()
    Note "install $i $n"
    $k = $session.CreateUpdateInstaller(); $k.Updates = $one
    if ($k.Install().RebootRequired) { $restart = $true }
  }
  if ($restart) { Note 'restart' } else { Note 'done' }
} catch { Note ('error ' + $_.Exception.Message) }
"#;

#[cfg(windows)]
fn run() -> Result<(), String> {
    use base64::Engine as _;
    let note = std::env::temp_dir().join(format!("hydra-updates-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&note);
    let script = INSTALL.replace("%NOTE%", &note.to_string_lossy().replace('\'', "''"));
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut child = super::setup_file::powershell(
        "Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand',$env:HYDRA_SCRIPT",
    )
    .env("HYDRA_SCRIPT", encoded)
    .spawn()
    .map_err(|e| e.to_string())?;
    let mut last = String::new();
    let status = loop {
        if let Ok(text) = std::fs::read_to_string(&note)
            && text != last
        {
            if let Some(work) = parse_note(&text) {
                update(|state| state.work = work);
            }
            last = text;
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(700));
    };
    let last = std::fs::read_to_string(&note).unwrap_or(last);
    let _ = std::fs::remove_file(&note);
    match last.trim() {
        "done" | "restart" => Ok(()),
        text if text.starts_with("error ") => Err(text.to_string()),
        // the permission was refused, or it died half way
        _ => Err(format!("it did not finish ({status})")),
    }
}

#[cfg(not(windows))]
fn run() -> Result<(), String> {
    Err("Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_search() {
        let found = parse("R\r\nU 2026-12 Cumulative Update\r\nO\r\nU Defender\r\n");
        assert_eq!(found.waiting, ["2026-12 Cumulative Update", "Defender"]);
        assert_eq!((found.optional, found.restart), (1, true));
    }

    #[test]
    fn reads_the_notes() {
        assert_eq!(
            parse_note("install 2 3"),
            Some(Work::Running { installing: true, index: 2, count: 3 })
        );
        assert_eq!(parse_note("done"), None);
        assert_eq!(parse_note(""), None);
    }
}
