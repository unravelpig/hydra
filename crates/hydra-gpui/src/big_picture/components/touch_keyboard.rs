//! The system's touch keyboard for the taps of a handheld (Windows'): a tap
//! on a field opens it, the pad keeps Hydra's own keyboard, which it can
//! move along. When the system does not show its keyboard in a moment,
//! Hydra's opens in its place.
//!
//! The asking and the waiting happen on a thread of their own; the calls go
//! through `ui_thread::defer`, on the window's thread with nothing borrowed.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use gpui::{Context, Window};
use hydra_bp_nav::input_mode::InputMode;
use hydra_system::touch_keyboard::{self as system, Ask};

use super::input::{self, Field};
use crate::big_picture::app::BigPicture;
use crate::big_picture::nav;

/// The tap's own release comes first.
const SETTLE: Duration = Duration::from_millis(80);
/// How long the system has to show the keyboard after each way of asking.
/// (a second host call would close one that came late).
const PATIENCE: Duration = Duration::from_millis(1300);
const POLL: Duration = Duration::from_millis(100);
/// How often it is looked at while it shows (the player may close it).
const WATCH: Duration = Duration::from_millis(300);
/// After this many failures a tap opens Hydra's keyboard at once.
const MAX_FAILURES: u8 = 2;
/// The room between the field and the keyboard.
const MARGIN: f32 = 24.;

/// Each opening and closing takes a new number: a thread works only while
/// its number is the last.
static NUMBER: AtomicU64 = AtomicU64::new(0);
/// The input pane's own call opened the keyboard that shows: it closes it too.
static BY_PANE: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct TouchKeyboard {
    /// The field it types into.
    field: Option<gpui::WeakFocusHandle>,
    window: isize,
    /// Its top edge in the window, once it shows.
    top: Option<f32>,
    /// The page has made room for it.
    avoiding: bool,
    /// How many times in a row the system did not show it.
    failures: u8,
}

#[cfg(windows)]
fn handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
fn handle(_: &Window) -> Option<isize> {
    None
}

/// Runs `call` on the window's thread and waits for its answer.
fn on_window_thread<T: Send + 'static>(call: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    crate::ui_thread::defer(move || {
        let _ = tx.send(call());
    });
    rx.recv_timeout(Duration::from_secs(5)).ok()
}

/// Asks, waits for the keyboard, then follows it until it goes.
fn run(number: u64, window: isize) {
    let current = || NUMBER.load(Ordering::SeqCst) == number;
    let top = || on_window_thread(move || system::top(window)).flatten();
    std::thread::sleep(SETTLE);
    let mut shown = top();
    // the host first: the pane's call may say yes and show nothing (with a
    // hardware keyboard attached), and the keyboard then no longer closes
    // Xbox mode has no desktop behind: the keyboard comes at once or not at
    // all, and Hydra's own is better than waiting
    let xbox_mode = hydra_fse::xbox_mode_active();
    if shown.is_some() {
        log::info!("touch keyboard: there already, at {shown:?} (Xbox mode: {xbox_mode})");
    }
    let ways: &[Ask] = if xbox_mode {
        &[Ask::Host]
    } else {
        &[Ask::Host, Ask::Show, Ask::Host]
    };
    for &how in ways {
        if shown.is_some() || !current() {
            break;
        }
        let answer = on_window_thread(move || system::ask(window, how));
        log::info!("touch keyboard: {how:?}: {answer:?} (Xbox mode: {xbox_mode})");
        let asked = Instant::now();
        let patience = match how {
            // (a refusal: nothing to wait for)
            Ask::Show if !matches!(answer, Some(Ok(()))) => Duration::ZERO,
            _ => PATIENCE,
        };
        while shown.is_none() && current() && asked.elapsed() < patience {
            std::thread::sleep(POLL);
            shown = top();
        }
        log::info!(
            "touch keyboard: after {} ms: at {shown:?}, host running: {}",
            asked.elapsed().as_millis(),
            system::host_running()
        );
        if shown.is_some() {
            BY_PANE.store(how == Ask::Show, Ordering::Relaxed);
        }
    }
    if !current() {
        return;
    }
    let Some(mut last) = shown else {
        log::warn!("touch keyboard: the system did not show it, using Hydra's");
        report(number, State::Missing);
        return;
    };
    report(number, State::Shown(last));
    loop {
        std::thread::sleep(WATCH);
        if !current() {
            return;
        }
        match top() {
            Some(top) if top != last => {
                last = top;
                report(number, State::Shown(top));
            }
            Some(_) => {}
            None => {
                report(number, State::Closed);
                return;
            }
        }
    }
}

/// Closes the keyboard. One its host program opened stays with no program to
/// listen: a new one is started, and takes the order. A field that asks for
/// the keyboard meanwhile keeps it.
fn leave(number: u64, window: isize) {
    let showing = || {
        NUMBER.load(Ordering::SeqCst) == number
            && on_window_thread(move || system::top(window))
                .flatten()
                .is_some()
    };
    std::thread::sleep(Duration::from_millis(150));
    if !showing() {
        return;
    }
    if BY_PANE.swap(false, Ordering::Relaxed) {
        let answer = on_window_thread(move || system::hide(window));
        log::info!("touch keyboard: hide: {answer:?}");
        std::thread::sleep(Duration::from_millis(400));
    }
    // waits for the host to be there, or to be gone
    let host = |there: bool| {
        for _ in 0..30 {
            if system::host_running() == there {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    for settle in [250, 800, 1500] {
        if !showing() {
            return;
        }
        // the host that opened it only goes, and leaves it there: a new one
        // takes it along
        if system::close_host() {
            host(false);
        }
        if !showing() {
            return;
        }
        on_window_thread(system::start_host);
        host(true);
        std::thread::sleep(Duration::from_millis(settle));
        if !showing() {
            return;
        }
        let answer = system::close_host();
        log::info!("touch keyboard: closed through its host: {answer}");
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[derive(Clone, Copy)]
enum State {
    /// Its top edge, in the window's pixels.
    Shown(i32),
    Closed,
    Missing,
}

fn report(number: u64, state: State) {
    crate::ui_thread::invoke(move |cx| {
        let (Some(root), Some(window)) =
            (crate::big_picture::root(), crate::big_picture::window())
        else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| {
            root.update(cx, |root, cx| {
                if NUMBER.load(Ordering::SeqCst) != number {
                    return;
                }
                let keyboard = &mut root.touch_keyboard;
                match state {
                    State::Shown(top) => {
                        keyboard.failures = 0;
                        keyboard.top = Some(top as f32 / window.scale_factor());
                        keyboard.avoiding = false;
                    }
                    State::Closed => {
                        keyboard.field = None;
                        keyboard.top = None;
                        keyboard.avoiding = false;
                    }
                    State::Missing => {
                        keyboard.failures = keyboard.failures.saturating_add(1);
                        let field = keyboard.field.take().and_then(|field| input::field(&field));
                        if let Some(field) = field.filter(|field| field.focus.is_focused(window)) {
                            root.keyboard_open_own(field, window);
                        }
                    }
                }
                cx.notify();
            });
        });
    });
}

impl BigPicture {
    /// Opens the system's keyboard on `field`: false when this is not a tap
    /// for it (the pad, another system, one that did not show it before).
    pub(in crate::big_picture) fn touch_keyboard_open(
        &mut self,
        field: &Field,
        window: &Window,
    ) -> bool {
        if !system::available()
            || nav::input_mode() == InputMode::Gamepad
            || self.touch_keyboard.failures >= MAX_FAILURES
            || self.keyboard.is_open()
        {
            return false;
        }
        // it is there for this field already
        if self.touch_keyboard.top.is_some()
            && self.touch_keyboard.field.as_ref() == Some(&field.focus.downgrade())
        {
            return true;
        }
        let Some(handle) = handle(window) else {
            return false;
        };
        let number = NUMBER.fetch_add(1, Ordering::SeqCst) + 1;
        self.touch_keyboard.field = Some(field.focus.downgrade());
        self.touch_keyboard.window = handle;
        self.touch_keyboard.top = None;
        self.touch_keyboard.avoiding = false;
        std::thread::Builder::new()
            .name("touch-keyboard".into())
            .spawn(move || run(number, handle))
            .is_ok()
    }

    fn touch_keyboard_close(&mut self) {
        let number = NUMBER.fetch_add(1, Ordering::SeqCst) + 1;
        let window = self.touch_keyboard.window;
        self.touch_keyboard.field = None;
        self.touch_keyboard.top = None;
        self.touch_keyboard.avoiding = false;
        let _ = std::thread::Builder::new()
            .name("touch-keyboard".into())
            .spawn(move || leave(number, window));
    }

    /// Once per frame: it goes with its field, gives way to Hydra's keyboard
    /// when the pad takes over, and the field stays above it.
    pub(in crate::big_picture) fn touch_keyboard_effects(
        &mut self,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(key) = self.touch_keyboard.field.clone() else {
            return;
        };
        let field = input::field(&key).filter(|field| field.focus.is_focused(window));
        let Some(field) = field else {
            self.touch_keyboard_close();
            return;
        };
        if nav::input_mode() == InputMode::Gamepad {
            self.touch_keyboard_close();
            self.keyboard_open_own(field, window);
            return;
        }
        let Some(top) = self.touch_keyboard.top else {
            return;
        };
        if let Some(item) = field.info.focus_item.clone()
            && let Some(rect) = nav::item_bounds(&item)
            && f32::from(rect.bottom()) > top
            && !self.touch_keyboard.avoiding
        {
            self.touch_keyboard.avoiding = true;
            nav::scroll_item_above(&item, top, MARGIN, window);
        }
    }

    /// The room the page leaves at its bottom for the keyboard.
    pub(in crate::big_picture) fn touch_keyboard_room(&self, window: &Window) -> Option<f32> {
        let top = self.touch_keyboard.top.filter(|_| self.touch_keyboard.avoiding)?;
        Some((f32::from(window.viewport_size().height) - top).max(0.))
    }

    /// What the keyboard covers while it shows: a dialog stays over all of
    /// it (its buttons are under its field).
    pub(in crate::big_picture) fn touch_keyboard_height(&self, window: &Window) -> f32 {
        self.touch_keyboard.top.map_or(0., |top| {
            (f32::from(window.viewport_size().height) - top).max(0.)
        })
    }
}
