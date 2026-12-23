//! Big Picture on a handheld: what a small screen held in two hands needs
//! over the TV layout. A status bar in the header (the running download,
//! the network, the battery, the clock), the button hints along the bottom,
//! and denser pages.
//!
//! The `bigPictureHandheldLayout` preference decides: `"on"`, `"off"`, or
//! `"auto"` (the default), which is on for a device that runs on a battery.
//! `HYDRA_BP_HANDHELD=1` or `=0` overrides it, to look at either layout.

pub mod cleared;
pub mod dialogs;
pub mod hints;
pub mod looks;
pub mod status_bar;
pub mod style;
pub mod suspend_after;
pub mod top_bar;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde_json::Value;

pub const PREFERENCE_KEY: &str = "bigPictureHandheldLayout";

/// The preference's values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    On,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Auto, Mode::On, Mode::Off];

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::On => "on",
            Mode::Off => "off",
        }
    }

    pub fn parse(value: &str) -> Mode {
        match value {
            "on" => Mode::On,
            "off" => Mode::Off,
            _ => Mode::Auto,
        }
    }
}

/// The stored preference.
pub fn mode() -> Mode {
    crate::app::shared_preferences()
        .as_deref()
        .and_then(|preferences| preferences.get(PREFERENCE_KEY))
        .and_then(Value::as_str)
        .map(Mode::parse)
        .unwrap_or(Mode::Auto)
}

/// The device runs on a battery (read once: it does not change).
fn battery_device() -> bool {
    static BATTERY: OnceLock<bool> = OnceLock::new();
    *BATTERY.get_or_init(hydra_system::has_battery)
}

/// The layout in use: 0 not read yet, 1 on, 2 off.
static ENABLED: AtomicU8 = AtomicU8::new(0);

/// The handheld layout is on. Asked by every card and button of a frame, so
/// it answers from the last [`refresh`] (the preferences are a database
/// read).
pub fn enabled() -> bool {
    match ENABLED.load(Ordering::Relaxed) {
        0 => refresh(),
        on => on == 1,
    }
}

/// The layout is on, as far as is known (asked by the theme, which also
/// draws where nothing was read yet).
pub fn known_on() -> bool {
    ENABLED.load(Ordering::Relaxed) == 1
}

/// Reads the preference again: once a frame, before anything draws, so a
/// whole frame has one layout.
pub fn refresh() -> bool {
    let on = read_enabled();
    if on {
        style::load();
    }
    ENABLED.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

fn read_enabled() -> bool {
    match std::env::var("HYDRA_BP_HANDHELD").as_deref() {
        Ok("1") => return true,
        Ok("0") => return false,
        _ => {}
    }
    match mode() {
        Mode::On => true,
        Mode::Off => false,
        Mode::Auto => battery_device(),
    }
}

/// A controller button's name in an outlined box (LB, RB, MENU): quieter
/// than the white badge, for what frames the screen.
pub fn outline_badge(label: &'static str) -> gpui::Div {
    use gpui::{FontWeight, ParentElement, Styled, div, px};
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(24.))
        .min_w(px(32.))
        .px(px(7.))
        .rounded(px(crate::big_picture::theme::corner(7.)))
        .border(px(1.5))
        .border_color(crate::big_picture::theme::white(0.45))
        .text_color(crate::big_picture::theme::white(0.8))
        .text_size(px(11.))
        .line_height(px(13.))
        .font_weight(FontWeight::BOLD)
        .letter_spacing(px(0.4))
        .whitespace_nowrap()
        .child(label)
}

/// The handheld layout's accent: progress, what is in order.
pub fn accent() -> gpui::Rgba {
    style::accent()
}

/// An on / off switch (not a focus item: the row that holds it is).
pub fn switch(on: bool) -> gpui::Div {
    use gpui::{ParentElement, Styled, div, px};
    div()
        .relative()
        .flex_none()
        .w(px(52.))
        .h(px(30.))
        .rounded(crate::big_picture::theme::pill())
        .bg(if on {
            accent()
        } else {
            crate::big_picture::theme::white(0.2)
        })
        .child(
            div()
                .absolute()
                .top(px(3.))
                .left(px(if on { 25. } else { 3. }))
                .size(px(24.))
                .rounded(crate::big_picture::theme::pill())
                .bg(crate::big_picture::theme::white(1.)),
        )
}

/// A card row with an icon in its tile, a title, a line under it and a
/// switch: the row is the focus item, A or a click flips it.
pub fn switch_row(
    id: &'static str,
    icon_name: &'static str,
    title: gpui::SharedString,
    description: gpui::SharedString,
    on: bool,
    flip: crate::big_picture::nav::Handler,
    overrides: Option<hydra_bp_nav::FocusOverrides>,
) -> gpui::AnyElement {
    hints::toggles(id);
    row(id, icon_name, title, description, switch(on), flip, overrides)
}

/// [`switch_row`] with an id made on the way.
pub fn toggle_row(
    id: &str,
    icon_name: &'static str,
    title: gpui::SharedString,
    description: gpui::SharedString,
    on: bool,
    flip: crate::big_picture::nav::Handler,
) -> gpui::AnyElement {
    hints::toggles(id);
    row(id, icon_name, title, description, switch(on), flip, None)
}

/// A card row that leads somewhere: the same row with an arrow at its end.
pub fn link_row(
    id: &str,
    icon_name: &'static str,
    title: gpui::SharedString,
    description: gpui::SharedString,
    open: crate::big_picture::nav::Handler,
    overrides: Option<hydra_bp_nav::FocusOverrides>,
) -> gpui::AnyElement {
    use gpui::ParentElement as _;
    let arrow = gpui::div().child(crate::big_picture::components::icon(
        "caret-right",
        22.,
        crate::big_picture::theme::white(0.6),
    ));
    hints::opens(id);
    row(id, icon_name, title, description, arrow, open, overrides)
}

fn row(
    id: &str,
    icon_name: &'static str,
    title: gpui::SharedString,
    description: gpui::SharedString,
    end: gpui::Div,
    flip: crate::big_picture::nav::Handler,
    overrides: Option<hydra_bp_nav::FocusOverrides>,
) -> gpui::AnyElement {
    use crate::big_picture::nav::{self, elements::FocusItem};
    use crate::big_picture::theme;
    use gpui::prelude::FluentBuilder as _;
    use gpui::{FontWeight, InteractiveElement as _, IntoElement as _, ParentElement, Styled, div, px};
    let visible = nav::is_focus_visible(id);
    let mut item = FocusItem::new(id.to_string()).label(title.to_string());
    if let Some(overrides) = overrides {
        item = item.navigation_overrides(overrides);
    }
    item.primary(flip.clone())
        .on_click(flip)
        .wrap(
            div()
                .id(gpui::SharedString::from(id.to_string()))
                .relative()
                .flex()
                .items_center()
                .gap(px(theme::spacing(5.)))
                .w_full()
                .p(px(20.))
                .rounded(px(crate::big_picture::theme::corner(18.)))
                .bg(theme::white(0.045))
                .border_1()
                .border_color(theme::white(0.07))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(48.))
                        .rounded(px(crate::big_picture::theme::corner(12.)))
                        .bg(theme::white(0.08))
                        .child(crate::big_picture::components::icon(
                            icon_name,
                            24.,
                            theme::white(0.9),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(19.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::white(1.))
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(20.))
                                .text_color(theme::white(0.62))
                                .child(description),
                        ),
                )
                .child(end.flex_none())
                .when(visible, |d| {
                    d.child(crate::big_picture::components::outline(
                        3.,
                        3.,
                        18.,
                        theme::white(1.),
                    ))
                }),
        )
        .into_any_element()
}

/// The free space of the drive `path` is on (its nearest existing folder),
/// read at most every few seconds; the system reading's demo answers when
/// it is on.
pub fn free_space(path: &str) -> Option<u64> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    thread_local! {
        static READ: RefCell<HashMap<String, (Instant, Option<u64>)>> = RefCell::new(HashMap::new());
    }
    if std::env::var("HYDRA_SYSTEM_DEMO").is_ok_and(|v| v == "1") {
        return hydra_system::system_disk().map(|disk| disk.free);
    }
    READ.with(|read| {
        let mut read = read.borrow_mut();
        if let Some((at, free)) = read.get(path)
            && at.elapsed() < Duration::from_secs(5)
        {
            return *free;
        }
        let mut folder = Some(std::path::Path::new(path));
        let mut free = None;
        while let Some(candidate) = folder {
            if candidate.exists() {
                free = fs2::available_space(candidate).ok();
                break;
            }
            folder = candidate.parent();
        }
        read.insert(path.to_string(), (Instant::now(), free));
        free
    })
}

/// How many upright covers a row of `width` holds, `gap` apart: six on a
/// 1280px screen, more where the system's scale leaves more room.
pub fn cover_columns(width: f32, gap: f32) -> usize {
    (((width + gap) / (190. + gap)).round() as usize).clamp(3, 12)
}

/// How far a page reaches up under the header: the header's height, and
/// the bar's room off the screen's edge in the handheld layout.
pub fn header_pull() -> f32 {
    crate::big_picture::theme::HEADER_HEIGHT + if enabled() { top_bar::TOP_INSET } else { 0. }
}

/// Big Picture's window covers the screen again after a change of its
/// resolution (a game's profile, the system's settings): looked at while it
/// draws, twice a second at most.
pub fn cover_screen(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::time::{Duration, Instant};
    thread_local! {
        static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }
    if !cfg!(windows)
        || !enabled()
        || !window.is_fullscreen()
        || LAST.with(|last| {
            last.get()
                .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
        })
    {
        return;
    }
    LAST.with(|last| last.set(Some(Instant::now())));
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        hydra_system::program_window::cover_screen(handle.hwnd.get());
    }
}
