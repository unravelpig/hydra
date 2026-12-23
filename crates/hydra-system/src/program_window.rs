//! The windows of a program Hydra started: whether one is in front, and
//! bringing it back there. A game's window may belong to another executable
//! of its folder than the one that was started.

/// The window in front belongs to `executable`'s program.
pub fn in_front(executable: &str) -> bool {
    #[cfg(windows)]
    {
        imp::front_path().is_some_and(|path| belongs(&path, executable))
    }
    #[cfg(not(windows))]
    {
        let _ = executable;
        false
    }
}

/// The window in front is this program's.
pub fn own_in_front() -> bool {
    #[cfg(windows)]
    {
        imp::front_process() == std::process::id()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Brings `executable`'s largest window to the front; false when it has
/// none.
pub fn bring_to_front(executable: &str) -> bool {
    #[cfg(windows)]
    {
        imp::bring_to_front(executable)
    }
    #[cfg(not(windows))]
    {
        let _ = executable;
        false
    }
}

/// A full-screen `window` (its handle) that no longer covers its screen,
/// after a change of resolution, covers it again. From another thread: the
/// window hears of it as of any other change.
pub fn cover_screen(window: isize) {
    #[cfg(windows)]
    imp::cover_screen(window);
    #[cfg(not(windows))]
    let _ = window;
}

/// `path` is `executable`, or another program inside its folder (one of the
/// game's own: a folder of its own, not a drive or a folder of games).
#[cfg_attr(not(windows), allow(dead_code))]
fn belongs(path: &str, executable: &str) -> bool {
    let clean = |text: &str| text.replace('/', "\\").to_lowercase();
    let (path, executable) = (clean(path), clean(executable));
    if path == executable {
        return true;
    }
    let Some((folder, _)) = executable.rsplit_once('\\') else {
        return false;
    };
    folder.matches('\\').count() >= 2 && path.starts_with(&format!("{folder}\\"))
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GW_OWNER, GetForegroundWindow, GetWindow, GetWindowPlacement,
        GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
        SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
        ShowWindow, WINDOWPLACEMENT,
    };
    use windows::core::{BOOL, PWSTR};

    fn process_of(window: HWND) -> u32 {
        let mut process = 0;
        // SAFETY: a valid out pointer; a window that is gone leaves 0.
        unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
        process
    }

    fn path_of(process: u32) -> Option<String> {
        if process == 0 {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        // SAFETY: the handle is closed below; the buffer holds `length`.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let result = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            );
            let _ = CloseHandle(handle);
            result.ok()?;
        }
        Some(String::from_utf16_lossy(&buffer[..length as usize]))
    }

    pub fn front_process() -> u32 {
        // SAFETY: no arguments.
        process_of(unsafe { GetForegroundWindow() })
    }

    pub fn front_path() -> Option<String> {
        path_of(front_process())
    }

    pub fn cover_screen(window: isize) {
        let handle = HWND(window as _);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut now = RECT::default();
        // SAFETY: a window of this program and valid out pointers.
        let known = unsafe {
            !IsIconic(handle).as_bool()
                && GetMonitorInfoW(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST), &mut info)
                    .as_bool()
                && GetWindowRect(handle, &mut now).is_ok()
        };
        let screen = info.rcMonitor;
        if !known || now == screen {
            return;
        }
        std::thread::spawn(move || {
            // SAFETY: moving a window that may be gone by now fails.
            let _ = unsafe {
                SetWindowPos(
                    HWND(window as _),
                    None,
                    screen.left,
                    screen.top,
                    screen.right - screen.left,
                    screen.bottom - screen.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                )
            };
        });
    }

    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector `bring_to_front` passes, alive for the
        // enumeration.
        unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(window);
        true.into()
    }

    /// The window's area, its restored one while it is minimized.
    fn area(window: HWND) -> i64 {
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: a valid out pointer with its length set.
        if unsafe { GetWindowPlacement(window, &mut placement) }.is_err() {
            return 0;
        }
        let RECT {
            left,
            top,
            right,
            bottom,
        } = placement.rcNormalPosition;
        i64::from(right - left) * i64::from(bottom - top)
    }

    pub fn bring_to_front(executable: &str) -> bool {
        let mut windows: Vec<HWND> = Vec::new();
        // SAFETY: the vector outlives the call.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
        let own = std::process::id();
        let best = windows
            .into_iter()
            // SAFETY: windows of the enumeration; a gone one answers no.
            .filter(|window| unsafe {
                IsWindowVisible(*window).as_bool()
                    // (no owner comes as an error)
                    && !GetWindow(*window, GW_OWNER).is_ok_and(|w| !w.is_invalid())
                    || IsIconic(*window).as_bool()
            })
            .filter(|window| {
                let process = process_of(*window);
                process != own
                    && path_of(process).is_some_and(|path| super::belongs(&path, executable))
            })
            .max_by_key(|window| area(*window));
        let Some(window) = best else {
            return false;
        };
        // SAFETY: a live window; both calls may be refused, nothing else.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = BringWindowToTop(window);
            SetForegroundWindow(window).as_bool()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::belongs;

    #[test]
    fn a_games_programs() {
        let game = r"C:\Games\Elden Ring\Game\start_protected_game.exe";
        assert!(belongs(r"c:\games\elden ring\game\start_protected_game.exe", game));
        assert!(belongs(r"C:\Games\Elden Ring\Game\eldenring.exe", game));
        assert!(!belongs(r"C:\Games\Hydra\Hydra Neo.exe", game));
        // an executable loose in a folder of games: only itself
        assert!(!belongs(r"C:\Games\Other\other.exe", r"C:\Games\loose.exe"));
    }
}
