//! Windows' own touch keyboard, for a window that draws its text fields
//! itself: Windows cannot see those fields, so it does not open the keyboard
//! on a tap. Every call goes on the thread of the window's messages, with
//! nothing of the UI borrowed (COM may run other messages meanwhile).
//!
//! Elsewhere there is none: [`available`] is false.

/// How to ask for the keyboard, in the order to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The input pane's own call.
    Show,
    /// Its host program: started, or switched when it runs already (as the
    /// taskbar's keyboard button does). It closes an open keyboard: only for
    /// one that isn't there.
    Host,
}

pub fn available() -> bool {
    cfg!(windows)
}

/// Asks for the keyboard over `window`; it takes a moment to show, see
/// [`top`].
pub fn ask(window: isize, how: Ask) -> Result<(), String> {
    #[cfg(windows)]
    {
        match how {
            Ask::Show => imp::show(window),
            Ask::Host => imp::host(),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, how);
        Err("no touch keyboard on this system".into())
    }
}

/// Starts the keyboard's host program: a keyboard left without one listens
/// to nobody, and answers to the new one.
pub fn start_host() {
    #[cfg(windows)]
    imp::start_host();
}

/// The host program is there to take orders.
pub fn host_running() -> bool {
    #[cfg(windows)]
    {
        imp::host_running()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Tells the host program's window to close, as the keyboard's X does;
/// whether there was one to tell.
pub fn close_host() -> bool {
    #[cfg(windows)]
    {
        imp::close_host()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The input pane's own call, for a keyboard [`Ask::Show`] opened; whether
/// Windows says it did.
pub fn hide(window: isize) -> Result<bool, String> {
    #[cfg(windows)]
    {
        imp::hide(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Ok(false)
    }
}

/// The keyboard's top edge in `window`'s own pixels, `None` while it is not
/// showing.
pub fn top(window: isize) -> Option<i32> {
    #[cfg(windows)]
    {
        imp::top(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows::UI::ViewManagement::InputPane;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance,
    };
    use windows::Win32::System::WinRT::IInputPaneInterop;
    use windows::Win32::UI::Shell::{FrameworkInputPane, IFrameworkInputPane, ShellExecuteW};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetDesktopWindow, PostMessageW, SC_CLOSE, SW_SHOWNOACTIVATE, WM_SYSCOMMAND,
    };
    use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, w};

    /// The touch keyboard's host and its one method, `Toggle` (not in the
    /// SDK; the taskbar's button and other launchers use it).
    const TIP_HOST: GUID = GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
    const TIP_INVOCATION: GUID = GUID::from_u128(0x37c994e7_432b_4834_a2f7_dce1f13b834b);

    #[repr(C)]
    struct TipInvocationVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        toggle: unsafe extern "system" fn(*mut c_void, HWND) -> HRESULT,
    }

    fn hwnd(window: isize) -> HWND {
        HWND(window as *mut c_void)
    }

    fn text(error: windows::core::Error) -> String {
        format!("{} ({:#010x})", error.message(), error.code().0)
    }

    fn pane(window: isize) -> windows::core::Result<InputPane> {
        let interop = windows::core::factory::<InputPane, IInputPaneInterop>()?;
        // SAFETY: a window of this process.
        unsafe { interop.GetForWindow(hwnd(window)) }
    }

    pub fn show(window: isize) -> Result<(), String> {
        match pane(window).and_then(|pane| pane.TryShow()) {
            Ok(true) => Ok(()),
            Ok(false) => Err("Windows did not show it".into()),
            Err(e) => Err(text(e)),
        }
    }

    pub fn hide(window: isize) -> Result<bool, String> {
        pane(window).and_then(|pane| pane.TryHide()).map_err(text)
    }

    pub fn host_running() -> bool {
        host_window().is_some()
    }

    pub fn close_host() -> bool {
        // SAFETY: a message with no pointers.
        host_window().is_some_and(|host| unsafe {
            PostMessageW(
                Some(host),
                WM_SYSCOMMAND,
                WPARAM(SC_CLOSE as usize),
                LPARAM(0),
            )
            .is_ok()
        })
    }

    fn host_window() -> Option<HWND> {
        // SAFETY: constant strings.
        unsafe { FindWindowW(w!("IPTip_Main_Window"), PCWSTR::null()) }
            .ok()
            .filter(|window| !window.is_invalid())
    }

    pub fn host() -> Result<(), String> {
        if host_window().is_some() {
            toggle()
        } else {
            // it opens as it starts
            start_host();
            Ok(())
        }
    }

    fn toggle() -> Result<(), String> {
        // SAFETY: plain COM activation; the vtable is IUnknown's three
        // methods, then `Toggle(HWND)`. The reference `query` adds is
        // released here.
        unsafe {
            let host: IUnknown =
                CoCreateInstance(&TIP_HOST, None, CLSCTX_ALL).map_err(text)?;
            let mut tip: *mut c_void = std::ptr::null_mut();
            host.query(&TIP_INVOCATION, &mut tip).ok().map_err(text)?;
            let vtbl = *(tip as *const *const TipInvocationVtbl);
            let result = ((*vtbl).toggle)(tip, GetDesktopWindow());
            ((*vtbl).release)(tip);
            result.ok().map_err(text)
        }
    }

    pub fn start_host() {
        let common = std::env::var("CommonProgramW6432")
            .or_else(|_| std::env::var("CommonProgramFiles"))
            .unwrap_or_else(|_| r"C:\Program Files\Common Files".into());
        let path = HSTRING::from(format!(r"{common}\microsoft shared\ink\TabTip.exe"));
        // SAFETY: the strings outlive the call.
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNOACTIVATE,
            );
        }
    }

    pub fn top(window: isize) -> Option<i32> {
        // SAFETY: plain COM activation, then an out rectangle in screen
        // pixels (empty while the keyboard is hidden).
        let rect = unsafe {
            let pane: IFrameworkInputPane =
                CoCreateInstance(&FrameworkInputPane, None, CLSCTX_INPROC_SERVER).ok()?;
            pane.Location().ok()?
        };
        if rect.bottom <= rect.top || rect.right <= rect.left {
            return None;
        }
        let mut point = POINT {
            x: rect.left,
            y: rect.top,
        };
        // SAFETY: `point` is a valid in / out pointer.
        unsafe { ScreenToClient(hwnd(window), &mut point) }
            .as_bool()
            .then_some(point.y)
    }
}
