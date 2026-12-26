//! rfd's FileDialog, one at a time. rfd's dialogs run on a worker and
//! aren't modal to the main window, so a second click on "Explore..." could
//! open a second picker; a pick while another dialog is up returns nothing.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static OPEN: AtomicBool = AtomicBool::new(false);

struct Open;

impl Open {
    fn acquire() -> Option<Self> {
        OPEN.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::SeqCst);
    }
}

/// The window a dialog opens over (Windows; elsewhere it says nothing).
#[derive(Clone, Copy, Default)]
pub struct Owner(#[cfg_attr(not(windows), allow(dead_code))] Option<std::num::NonZeroIsize>);

impl Owner {
    pub fn of(window: &gpui::Window) -> Self {
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Win32(handle)) =
                HasWindowHandle::window_handle(window).map(|h| h.as_raw())
            {
                return Owner(Some(handle.hwnd));
            }
        }
        let _ = window;
        Owner(None)
    }
}

#[cfg(windows)]
impl raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let hwnd = self.0.ok_or(raw_window_handle::HandleError::Unavailable)?;
        let handle = raw_window_handle::Win32WindowHandle::new(hwnd);
        // SAFETY: the handle comes from the app's own open window
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

#[cfg(windows)]
impl raw_window_handle::HasDisplayHandle for Owner {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

pub struct FileDialog(rfd::FileDialog);

impl FileDialog {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(rfd::FileDialog::new())
    }

    /// Opens over `owner`, in front of it even in full screen.
    pub fn over(self, owner: Owner) -> Self {
        #[cfg(windows)]
        if owner.0.is_some() {
            return Self(self.0.set_parent(&owner));
        }
        let _ = owner;
        self
    }

    pub fn set_directory<P: AsRef<Path>>(self, path: P) -> Self {
        Self(self.0.set_directory(path))
    }

    pub fn add_filter(self, name: impl Into<String>, extensions: &[impl ToString]) -> Self {
        Self(self.0.add_filter(name, extensions))
    }

    pub fn set_title(self, title: impl Into<String>) -> Self {
        Self(self.0.set_title(title))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self(self.0.set_file_name(name))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        let _open = Open::acquire()?;
        self.0.pick_file()
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        let _open = Open::acquire()?;
        self.0.pick_files()
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        let _open = Open::acquire()?;
        self.0.pick_folder()
    }

    pub fn pick_folders(self) -> Option<Vec<PathBuf>> {
        let _open = Open::acquire()?;
        self.0.pick_folders()
    }

    pub fn save_file(self) -> Option<PathBuf> {
        let _open = Open::acquire()?;
        self.0.save_file()
    }
}
