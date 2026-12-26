//! The System settings tab (the handheld layout's): what a handheld's
//! owner changes without leaving Big Picture. Connections (Wi-Fi and
//! Bluetooth), sound and display (volume, brightness), the storage, the
//! graphics driver and the system's updates, each with a way into the
//! system's own page for the rest.
//!
//! Everything comes from `hydra-system`; what the platform can't answer is
//! left out. The readings may take a while (the brightness and the graphics
//! cards are a PowerShell query on Windows), so they run off the UI thread.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use hydra_bp_data::toast::ToastOptions;
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_system::{Disk, Gpu, RadioKind, Radios, SettingsPage, Volume};

use super::player;
use super::section::header_return;
use crate::big_picture::components::button::{Button, Size, Variant};
use crate::big_picture::components::icon;
use crate::big_picture::nav::{self, Handler, elements::Group};
use crate::big_picture::theme;

const REGION_ID: &str = "system-settings-region";
const WIFI: &str = "system-wifi";
const BLUETOOTH: &str = "system-bluetooth";
const NETWORK_SETTINGS: &str = "system-network-settings";
const BLUETOOTH_SETTINGS: &str = "system-bluetooth-settings";
const VOLUME_DOWN: &str = "system-volume-down";
const VOLUME_UP: &str = "system-volume-up";
const MUTE: &str = "system-mute";
const BRIGHTNESS_DOWN: &str = "system-brightness-down";
const BRIGHTNESS_UP: &str = "system-brightness-up";
const SOUND_SETTINGS: &str = "system-sound-settings";
const DISPLAY_SETTINGS: &str = "system-display-settings";
const STORAGE_SETTINGS: &str = "system-storage-settings";
const CHECK_UPDATES: &str = "system-check-updates";
const HYDRA_UPDATES: &str = "system-hydra-updates";
const INTEL_DRIVER: &str = "system-intel-driver";
const WINDOWS_UPDATES: &str = "system-windows-updates";
const CONTROLLERS: &str = "system-controllers";
const POWER: &str = "system-power";
const DATE_TIME: &str = "system-date-time";

/// One press of - / + on the volume and the brightness.
const STEP: i16 = 10;

#[derive(Default, Clone)]
pub struct SystemState {
    /// The tab is showing (its readings were asked for).
    pub requested: bool,
    loaded: bool,
    radios: Radios,
    volume: Option<Volume>,
    brightness: Option<u8>,
    disk: Option<Disk>,
    gpus: Vec<Gpu>,
}

fn tr(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.settings_system_{key}"), default)
}

/// The changes asked for so far: a reading taken before the last one is
/// out of date.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// The last change of each kind ([`Change`]).
static LAST: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// One change at a time.
static WORKING: Mutex<()> = Mutex::new(());

/// What a change is about: a later one of the same kind replaces it.
#[derive(Clone, Copy)]
enum Change {
    Wifi,
    Bluetooth,
    Volume,
    Mute,
    Brightness,
}

/// The last readings: the tab opens on them, and they are read again
/// behind it.
static LAST_READ: Mutex<Option<SystemState>> = Mutex::new(None);

/// What the tab opens with.
pub fn opening() -> SystemState {
    SystemState {
        requested: true,
        ..LAST_READ
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_default()
    }
}

/// `change` on the readings kept, and on the tab when it shows.
fn update(change: impl FnOnce(&mut SystemState), cx: &mut App) {
    let state = {
        let mut last = LAST_READ.lock().unwrap_or_else(|e| e.into_inner());
        let state = last.get_or_insert_with(Default::default);
        change(state);
        state.clone()
    };
    let Some(root) = crate::big_picture::root() else {
        return;
    };
    root.update(cx, |root, cx| {
        let page = &mut root.pages.settings;
        if page.system.requested {
            page.system = SystemState {
                requested: true,
                ..state
            };
            cx.notify();
        }
    });
}

/// Reads everything: what answers at once first, then the brightness and
/// the graphics cards (PowerShell queries on Windows). A value changed while
/// it was read keeps the change.
pub fn load(_cx: &mut App) {
    let changes = CHANGES.load(Ordering::SeqCst);
    let current = move || CHANGES.load(Ordering::SeqCst) == changes;
    crate::ui_thread::spawn(
        "bp-settings-system",
        || {
            (
                hydra_system::radios(),
                hydra_system::volume(),
                hydra_system::system_disk(),
            )
        },
        move |(radios, volume, disk), cx| {
            update(
                |state| {
                    if current() || !state.loaded {
                        state.radios = radios;
                        state.volume = volume;
                    }
                    state.disk = disk;
                    state.loaded = true;
                },
                cx,
            )
        },
    );
    crate::ui_thread::spawn("bp-settings-brightness", hydra_system::brightness, {
        move |brightness, cx| {
            if current() {
                update(|state| state.brightness = brightness, cx);
            }
        }
    });
    // (they don't change while Hydra runs)
    let known = LAST_READ
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|state| !state.gpus.is_empty());
    if !known {
        crate::ui_thread::spawn("bp-settings-gpus", hydra_system::gpus, |gpus, cx| {
            update(|state| state.gpus = gpus, cx)
        });
    }
}

/// Shows `change` at once, runs `work` off the UI thread, then reads the
/// values again (a failure shows as a toast and the old value comes back).
/// Presses come faster than the system answers: the changes run one by one,
/// one replaced by a later one of its kind is skipped, and only the last
/// of a kind reads its value back.
fn apply(
    kind: Change,
    change: impl FnOnce(&mut SystemState),
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
    cx: &mut App,
) {
    update(change, cx);
    let number = CHANGES.fetch_add(1, Ordering::SeqCst) + 1;
    LAST[kind as usize].store(number, Ordering::SeqCst);
    let last = move || LAST[kind as usize].load(Ordering::SeqCst) == number;
    crate::ui_thread::spawn(
        "bp-settings-system-apply",
        move || {
            let _one = WORKING.lock().unwrap_or_else(|e| e.into_inner());
            if !last() {
                return (Ok(()), None);
            }
            let result = work();
            (result, last().then(|| kind.read()))
        },
        move |(result, reading), cx| {
            if let Err(message) = result {
                failed(message, cx);
            }
            if let Some(reading) = reading
                && last()
            {
                update(|state| reading.store(state), cx);
            }
        },
    );
}

/// What a change is read back as.
enum Reading {
    Radios(Radios),
    Volume(Option<Volume>),
    Brightness(Option<u8>),
}

impl Change {
    fn read(self) -> Reading {
        match self {
            Change::Wifi | Change::Bluetooth => Reading::Radios(hydra_system::radios()),
            Change::Volume | Change::Mute => Reading::Volume(hydra_system::volume()),
            Change::Brightness => Reading::Brightness(hydra_system::brightness()),
        }
    }
}

impl Reading {
    fn store(self, state: &mut SystemState) {
        match self {
            Reading::Radios(radios) => state.radios = radios,
            Reading::Volume(volume) => state.volume = volume,
            Reading::Brightness(brightness) => state.brightness = brightness,
        }
    }
}

fn failed(message: String, cx: &mut App) {
    log::warn!("system settings: {message}");
    crate::big_picture::components::toast::show_error(
        tr("failed", "Could not change that setting").to_string(),
        ToastOptions {
            message: Some(message),
            duration: Some(6000),
            ..Default::default()
        },
        cx,
    );
}

/// Runs `work` (opening a page of the system's) off the UI thread.
fn launch(work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    crate::ui_thread::spawn("bp-settings-system-open", work, |result, cx| {
        if let Err(message) = result {
            failed(message, cx);
        }
    });
}

/// Opens one of the system's own pages.
fn open(page: SettingsPage) -> Handler {
    Handler::new(move |_, _| launch(move || hydra_system::open_settings(page)))
}

fn stepped(level: u8, delta: i16) -> u8 {
    (i16::from(level) + delta).clamp(0, 100) as u8
}

fn set_volume(level: u8, cx: &mut App) {
    apply(
        Change::Volume,
        move |state| {
            state.volume = Some(Volume {
                level,
                muted: false,
            })
        },
        move || {
            hydra_system::set_muted(false)?;
            hydra_system::set_volume(level)
        },
        cx,
    );
}

fn set_brightness(level: u8, cx: &mut App) {
    apply(
        Change::Brightness,
        move |state| state.brightness = Some(level),
        move || hydra_system::set_brightness(level),
        cx,
    );
}

fn volume_step(delta: i16) -> Handler {
    Handler::new(move |_, cx| {
        let Some(root) = crate::big_picture::root() else {
            return;
        };
        let Some(volume) = root.read(cx).pages.settings.system.volume else {
            return;
        };
        set_volume(stepped(volume.level, delta), cx);
    })
}

fn brightness_step(delta: i16) -> Handler {
    Handler::new(move |_, cx| {
        let Some(root) = crate::big_picture::root() else {
            return;
        };
        let Some(brightness) = root.read(cx).pages.settings.system.brightness else {
            return;
        };
        set_brightness(stepped(brightness, delta), cx);
    })
}

/// What a level's track sets.
type SetLevel = fn(u8, &mut App);

/// The dimmest a finger leaves the screen: at 0 it could not find the way
/// back.
const DIMMEST: u8 = 5;

/// The level under `x` on a track, in steps of 5.
fn level_at(x: f32, left: f32, width: f32) -> u8 {
    if width <= 0. {
        return 0;
    }
    let step = 5.;
    ((((x - left) / width).clamp(0., 1.) * 100. / step).round() * step) as u8
}

thread_local! {
    /// The track a finger is on, and whether it already moves the level.
    static SLIDING: std::cell::Cell<Option<(&'static str, bool)>> =
        const { std::cell::Cell::new(None) };
}

/// A track's touch area, taller than what is drawn: a tap sets the level,
/// and a finger that goes sideways takes it along (up or down moves the
/// page).
fn slide_area(key: &'static str, level: u8, set: SetLevel) -> AnyElement {
    let area = std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
    let (read, tapped) = (area.clone(), area.clone());
    let at = |area: gpui::Bounds<gpui::Pixels>, x: gpui::Pixels| {
        level_at(
            f32::from(x),
            f32::from(area.origin.x),
            f32::from(area.size.width),
        )
    };
    div()
        .id(key)
        .absolute()
        .left_0()
        .right_0()
        .top(px(-20.))
        .bottom(px(-20.))
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| {
            SLIDING.set(Some((key, false)));
            nav::touch::on_row();
        })
        .on_click(move |event, window, cx| {
            if !nav::touch::dragged() {
                set(at(tapped.get(), event.position().x), cx);
                window.refresh();
            }
        })
        .child(
            gpui::canvas(
                move |bounds, _, _| area.set(bounds),
                move |_, _, window, _| {
                    window.on_mouse_event(
                        move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Bubble {
                                return;
                            }
                            let Some((on, mut moving)) = SLIDING.get().filter(|(on, _)| *on == key)
                            else {
                                return;
                            };
                            if event.pressed_button != Some(gpui::MouseButton::Left) {
                                SLIDING.set(None);
                                return;
                            }
                            if !moving && nav::touch::take_sideways() {
                                moving = true;
                                SLIDING.set(Some((on, true)));
                            }
                            let to = at(read.get(), event.position.x);
                            if moving && to != level {
                                set(to, cx);
                                window.refresh();
                            }
                        },
                    );
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// A level's track: the filled part and the value.
fn track(level: u8, dimmed: bool, (key, set): (&'static str, SetLevel)) -> AnyElement {
    div()
        .flex()
        .flex_1()
        .items_center()
        .gap(px(theme::spacing(4.)))
        .min_w_0()
        .child(
            div()
                .relative()
                .flex_1()
                .h(px(8.))
                .rounded(px(crate::big_picture::theme::corner(4.)))
                .bg(theme::white(0.12))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(gpui::relative(f32::from(level) / 100.))
                        .rounded(px(crate::big_picture::theme::corner(4.)))
                        .bg(theme::white(if dimmed { 0.35 } else { 0.9 })),
                )
                .child(slide_area(key, level, set)),
        )
        .child(
            div()
                .flex_none()
                .w(px(48.))
                .text_size(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text())
                .child(format!("{level}%")),
        )
        .into_any_element()
}

/// A level: its icon and name, - , the track, + .
#[allow(clippy::too_many_arguments)]
fn level_row(
    icon_name: &'static str,
    label: SharedString,
    level: u8,
    dimmed: bool,
    slide: (&'static str, SetLevel),
    down: (&'static str, Handler),
    up: (&'static str, Handler),
    overrides: &HashMap<String, FocusOverrides>,
    window: &mut Window,
) -> AnyElement {
    let mut button = |(id, handler): (&'static str, Handler), glyph: &'static str| {
        let mut button = Button::new(id, "")
            .size(Size::Icon)
            .variant(Variant::Secondary)
            .icon(glyph, 24.)
            .on_click(handler);
        if let Some(o) = overrides.get(id) {
            button = button.navigation_overrides(o.clone());
        }
        button.label = None;
        button.render(window)
    };
    div()
        .flex()
        .items_center()
        .gap(px(theme::spacing(4.)))
        .w_full()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::spacing(3.)))
                .w(px(180.))
                .text_size(px(16.))
                .text_color(theme::text())
                .child(icon(icon_name, 24., theme::white(0.9)))
                .child(label),
        )
        .child(button(down, "minus-circle"))
        .child(track(level, dimmed, slide))
        .child(button(up, "plus-circle"))
        .into_any_element()
}

fn size_label(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.;
    if gb >= 100. {
        format!("{gb:.0} GB")
    } else {
        format!("{gb:.1} GB")
    }
}

/// A line of a details card: the name, then the value.
fn detail(name: SharedString, value: String) -> AnyElement {
    div()
        .flex()
        .justify_between()
        .gap(px(theme::spacing(6.)))
        .w_full()
        .text_size(px(15.))
        .child(div().text_color(theme::text_secondary()).child(name))
        .child(
            div()
                .text_color(theme::text())
                .font_weight(FontWeight::MEDIUM)
                .child(value),
        )
        .into_any_element()
}

/// The parts the System settings come in: each is a row of the settings
/// list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Connections,
    Sound,
    Storage,
    Battery,
    Style,
    Updates,
    More,
}

impl Part {
    /// The part a settings tab shows.
    pub fn of(tab: &str) -> Part {
        match tab {
            "system-sound" => Part::Sound,
            "system-storage" => Part::Storage,
            "system-battery" => Part::Battery,
            "system-style" => Part::Style,
            "system-updates" => Part::Updates,
            "system-more" => Part::More,
            _ => Part::Connections,
        }
    }
}

/// What the network is, in a few words (the list's row and Wi-Fi's own).
pub fn link_label() -> String {
    match crate::services::system_status::get().link {
        hydra_system::Link::Wifi { name, .. } if !name.is_empty() => name,
        hydra_system::Link::Wifi { .. } => tr("wifi_connected", "Connected").to_string(),
        hydra_system::Link::Wired => tr("wired", "Wired").to_string(),
        hydra_system::Link::Offline => tr("offline", "Not connected").to_string(),
    }
}

/// What a part's row of the settings list says at its end.
pub fn summary(state: &SystemState, part: Part) -> Option<String> {
    match part {
        Part::Connections => Some(link_label()),
        Part::Storage => crate::services::game_space::state()
            .disk
            .or(state.disk)
            .filter(|disk| disk.total > 0)
            .map(|disk| size_label(disk.free)),
        Part::Sound => state.volume.map(|volume| {
            if volume.muted {
                tr("muted", "Muted").to_string()
            } else {
                format!("{}%", volume.level)
            }
        }),
        Part::Updates => match UPDATES_READY.with(std::cell::Cell::get) {
            0 => None,
            1 => Some(tr("updates_one", "1 new").to_string()),
            n => Some(tr("updates_some", "{{n}} new").replace("{{n}}", &n.to_string())),
        },
        Part::Battery => crate::services::system_status::get()
            .battery
            .map(|battery| format!("{}%", battery.percent)),
        Part::Style | Part::More => None,
    }
}

/// A card around a control that is not a row of its own.
pub(super) fn panel(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::spacing(4.)))
        .w_full()
        .p(px(20.))
        .rounded(px(crate::big_picture::theme::corner(18.)))
        .bg(theme::white(0.045))
        .border_1()
        .border_color(theme::white(0.07))
        .children(children)
        .into_any_element()
}

pub fn render(state: &SystemState, part: Part, width: f32, window: &mut Window) -> AnyElement {
    use crate::big_picture::handheld::{link_row, switch_row};
    if !state.loaded {
        return div()
            .text_size(px(14.))
            .text_color(theme::text_secondary())
            .child(tr("loading", "Reading the system's settings…"))
            .into_any_element();
    }
    let gpu_id = |index: usize| format!("system-gpu-driver-{index}");

    let (intel, windows) = if part == Part::Updates {
        crate::services::intel_driver::check(false);
        crate::services::windows_updates::check(false);
        (
            crate::services::intel_driver::state(),
            crate::services::windows_updates::state(),
        )
    } else {
        Default::default()
    };
    // Intel's card has a row of its own
    let own_page =
        |gpu: &Gpu| gpu.vendor == hydra_system::GpuVendor::Intel && intel.installed.is_some();
    let space = crate::services::game_space::state();
    // the rows, top to bottom, for the focus to step through
    let mut rows: Vec<Vec<String>> = Vec::new();
    let row = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    match part {
        Part::Connections => {
            if state.radios.wifi.is_some() {
                rows.push(row(&[WIFI]));
            }
            rows.push(row(&[NETWORK_SETTINGS]));
            if state.radios.bluetooth.is_some() {
                rows.push(row(&[BLUETOOTH]));
            }
            rows.push(row(&[BLUETOOTH_SETTINGS]));
        }
        Part::Sound => {
            if state.volume.is_some() {
                rows.push(row(&[VOLUME_DOWN, VOLUME_UP]));
                rows.push(row(&[MUTE]));
            }
            if state.brightness.is_some() {
                rows.push(row(&[BRIGHTNESS_DOWN, BRIGHTNESS_UP]));
            }
            rows.push(row(&[SOUND_SETTINGS]));
            rows.push(row(&[DISPLAY_SETTINGS]));
        }
        Part::Storage => {
            crate::services::game_space::refresh();
            rows.push(row(&[STORAGE_SETTINGS]));
            for index in 0..space.entries.as_ref().map_or(0, Vec::len) {
                rows.push(vec![player::space_id(index)]);
            }
        }
        Part::Battery => {
            for index in 0..player::battery_games().len() {
                rows.push(vec![player::battery_id(index)]);
            }
        }
        Part::Style => {
            rows.extend(player::look_ids());
            rows.push(row(&[player::ACCENT]));
            rows.push(row(&[player::BACKGROUND]));
            rows.extend(player::home_row_ids());
        }
        Part::Updates => {
            rows.push(row(&[HYDRA_UPDATES]));
            if intel.installed.is_some() {
                rows.push(row(&[INTEL_DRIVER]));
            }
            if windows.available {
                rows.push(row(&[WINDOWS_UPDATES]));
            }
            rows.push(row(&[CHECK_UPDATES]));
            for (index, gpu) in state.gpus.iter().enumerate() {
                if gpu.driver_page().is_some() && !own_page(gpu) {
                    rows.push(vec![gpu_id(index)]);
                }
            }
        }
        Part::More => {
            rows.push(row(&[CONTROLLERS]));
            rows.push(row(&[POWER]));
            rows.push(row(&[DATE_TIME]));
        }
    }
    let overrides = row_navigation(&rows);
    let overrides_of = |id: &str| overrides.get(id).cloned();

    let link = |id: &'static str,
                icon_name: &'static str,
                title: SharedString,
                description: SharedString,
                page: SettingsPage| {
        link_row(
            id,
            icon_name,
            title,
            description,
            open(page),
            overrides_of(id),
        )
    };

    Group::vertical(REGION_ID).scope(|| {
        let mut items: Vec<AnyElement> = Vec::new();
        match part {
            Part::Connections => {
                if let Some(on) = state.radios.wifi {
                    items.push(switch_row(
                        WIFI,
                        "wifi-high",
                        tr("wifi", "Wi-Fi"),
                        if on {
                            link_label().into()
                        } else {
                            tr("off", "Off")
                        },
                        on,
                        Handler::new(move |_, cx| {
                            let checked = !on;
                            apply(
                                Change::Wifi,
                                move |state| state.radios.wifi = Some(checked),
                                move || hydra_system::set_radio(RadioKind::Wifi, checked),
                                cx,
                            );
                        }),
                        overrides_of(WIFI),
                    ));
                }
                items.push(link(
                    NETWORK_SETTINGS,
                    "globe",
                    tr("networks", "Choose a network"),
                    tr(
                        "networks_description",
                        "The networks in range, and their passwords",
                    ),
                    SettingsPage::Wifi,
                ));
                if let Some(on) = state.radios.bluetooth {
                    items.push(switch_row(
                        BLUETOOTH,
                        "bluetooth",
                        tr("bluetooth", "Bluetooth"),
                        if on { tr("on", "On") } else { tr("off", "Off") },
                        on,
                        Handler::new(move |_, cx| {
                            let checked = !on;
                            apply(
                                Change::Bluetooth,
                                move |state| state.radios.bluetooth = Some(checked),
                                move || hydra_system::set_radio(RadioKind::Bluetooth, checked),
                                cx,
                            );
                        }),
                        overrides_of(BLUETOOTH),
                    ));
                }
                items.push(link(
                    BLUETOOTH_SETTINGS,
                    "game-controller",
                    tr("devices", "Pair a device"),
                    tr("devices_description", "Controllers, headphones, keyboards"),
                    SettingsPage::Bluetooth,
                ));
            }
            Part::Sound => {
                if let Some(volume) = state.volume {
                    items.push(panel(vec![level_row(
                        "speaker-high",
                        tr("volume", "Volume"),
                        volume.level,
                        volume.muted,
                        ("system-volume-track", set_volume),
                        (VOLUME_DOWN, volume_step(-STEP)),
                        (VOLUME_UP, volume_step(STEP)),
                        &overrides,
                        window,
                    )]));
                    let muted = volume.muted;
                    items.push(switch_row(
                        MUTE,
                        "speaker-high",
                        tr("mute", "Mute"),
                        tr(
                            "mute_description",
                            "No sound from the device or its headphones",
                        ),
                        muted,
                        Handler::new(move |_, cx| {
                            let muted = !muted;
                            apply(
                                Change::Mute,
                                move |state| {
                                    if let Some(volume) = &mut state.volume {
                                        volume.muted = muted;
                                    }
                                },
                                move || hydra_system::set_muted(muted),
                                cx,
                            );
                        }),
                        overrides_of(MUTE),
                    ));
                }
                if let Some(brightness) = state.brightness {
                    items.push(panel(vec![level_row(
                        "sun",
                        tr("brightness", "Brightness"),
                        brightness,
                        false,
                        ("system-brightness-track", |level, cx| {
                            set_brightness(level.max(DIMMEST), cx)
                        }),
                        (BRIGHTNESS_DOWN, brightness_step(-STEP)),
                        (BRIGHTNESS_UP, brightness_step(STEP)),
                        &overrides,
                        window,
                    )]));
                }
                items.push(link(
                    SOUND_SETTINGS,
                    "speaker-high",
                    tr("sound_settings", "Sound output"),
                    tr(
                        "sound_settings_description",
                        "Speakers, headphones, the microphone",
                    ),
                    SettingsPage::Sound,
                ));
                items.push(link(
                    DISPLAY_SETTINGS,
                    "monitor",
                    tr("display_settings", "Resolution and refresh rate"),
                    tr(
                        "display_settings_description",
                        "Also HDR, scaling and external screens",
                    ),
                    SettingsPage::Display,
                ));
            }
            Part::Storage => {
                if let Some(disk) = space.disk.or(state.disk)
                    && disk.total > 0
                {
                    let used = disk.total.saturating_sub(disk.free);
                    let fraction = (used as f64 / disk.total as f64) as f32;
                    items.push(panel(vec![
                        div()
                            .flex()
                            .items_end()
                            .gap(px(theme::spacing(2.)))
                            .child(
                                div()
                                    .text_size(px(40.))
                                    .line_height(px(44.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::white(1.))
                                    .child(size_label(disk.free)),
                            )
                            .child(
                                div()
                                    .pb(px(6.))
                                    .text_size(px(17.))
                                    .text_color(theme::white(0.7))
                                    .child(
                                        tr("storage_free_of", "free of {{n}}")
                                            .replace("{{n}}", &size_label(disk.total)),
                                    ),
                            )
                            .into_any_element(),
                        div()
                            .relative()
                            .w_full()
                            .h(px(8.))
                            .rounded(px(crate::big_picture::theme::corner(4.)))
                            .bg(theme::white(0.12))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .bottom_0()
                                    .w(gpui::relative(fraction.clamp(0., 1.)))
                                    .rounded(px(crate::big_picture::theme::corner(4.)))
                                    .bg(if fraction > 0.9 {
                                        theme::error()
                                    } else {
                                        crate::big_picture::handheld::accent()
                                    }),
                            )
                            .into_any_element(),
                    ]));
                }
                items.push(link(
                    STORAGE_SETTINGS,
                    "hard-drives",
                    tr("storage_settings", "Manage storage"),
                    tr(
                        "storage_settings_description",
                        "What takes up the space, and how to free it",
                    ),
                    SettingsPage::Storage,
                ));
                items.extend(player::space(&space, &overrides));
            }
            Part::Battery => items.extend(player::battery(&overrides)),
            Part::Style => items.extend(player::style_page(&overrides, width, window)),
            Part::Updates => {
                // Hydra's own updates: this copy can stay as it is (a
                // build of one's own, which an official update would replace)
                let on = !crate::services::app_update::official_off();
                items.push(switch_row(
                    HYDRA_UPDATES,
                    "arrows-clockwise",
                    tr("hydra_official_updates", "Official Hydra updates"),
                    if on {
                        format!(
                            "{} · {}",
                            hydra_core::config::app_version(),
                            tr("hydra_updates", "updates itself when you close it")
                        )
                        .into()
                    } else {
                        format!(
                            "{} · {}",
                            hydra_core::config::app_version(),
                            tr("hydra_updates_off", "stays on this version")
                        )
                        .into()
                    },
                    on,
                    Handler::new(move |_, cx| {
                        crate::services::app_update::set_official_off(on, cx);
                        if let Some(root) = crate::big_picture::root() {
                            root.update(cx, |_, cx| cx.notify());
                        }
                    }),
                    overrides_of(HYDRA_UPDATES),
                ));
                if intel.installed.is_some() {
                    items.push(intel_driver_row(&intel, overrides_of(INTEL_DRIVER)));
                }
                if windows.available {
                    items.push(windows_updates_row(&windows, overrides_of(WINDOWS_UPDATES)));
                }
                items.push(link_row(
                    CHECK_UPDATES,
                    "fe-windows-logo",
                    if windows.available {
                        tr("windows_page", "Windows Update page")
                    } else {
                        tr("system_updates", "System")
                    },
                    tr(
                        "system_updates_description",
                        "Security fixes, and the firmware and drivers the manufacturer ships",
                    ),
                    Handler::new(|_, _| launch(hydra_system::check_system_updates)),
                    overrides_of(CHECK_UPDATES),
                ));
                for (index, gpu) in state.gpus.iter().enumerate() {
                    if own_page(gpu) {
                        continue;
                    }
                    let version = match &gpu.driver_date {
                        Some(date) => {
                            format!("{} {} · {date}", tr("driver", "Driver"), gpu.driver_version)
                        }
                        None => format!("{} {}", tr("driver", "Driver"), gpu.driver_version),
                    };
                    match gpu.driver_page() {
                        Some(page) => {
                            let id = gpu_id(index);
                            items.push(link_row(
                                &id,
                                "monitor",
                                gpu.name.clone().into(),
                                format!(
                                    "{version} · {}",
                                    tr("driver_page", "Get the latest driver")
                                )
                                .into(),
                                Handler::new(move |_, cx| cx.open_url(page)),
                                overrides_of(&id),
                            ));
                        }
                        None => items.push(panel(vec![detail(gpu.name.clone().into(), version)])),
                    }
                }
            }
            Part::More => {
                items.push(link(
                    CONTROLLERS,
                    "game-controller",
                    tr("controllers", "Controllers"),
                    tr("controllers_description", "Buttons, sticks and vibration"),
                    SettingsPage::Controllers,
                ));
                items.push(link(
                    POWER,
                    "lightning",
                    tr("power", "Power and battery"),
                    tr(
                        "power_description",
                        "Power mode, sleep and what drains the battery",
                    ),
                    SettingsPage::Power,
                ));
                items.push(link(
                    DATE_TIME,
                    "clock",
                    tr("date_time", "Date and time"),
                    tr("date_time_description", "The time zone and the clock"),
                    SettingsPage::DateTime,
                ));
            }
        }
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(theme::spacing(3.)))
            .w_full()
            .child(nav::elements::region_probe(REGION_ID))
            .children(items)
            .into_any_element()
    })
}

/// Intel's graphics driver: the version, and a press looks for a new one or
/// installs it.
fn intel_driver_row(
    state: &crate::services::intel_driver::State,
    overrides: Option<FocusOverrides>,
) -> AnyElement {
    use crate::services::intel_driver::{self, Work};
    let ready = state.update_ready();
    let latest = state.latest.as_ref().map_or("", |l| l.version.as_str());
    let status = match state.work {
        Work::Checking => tr("own_checking", "Looking for updates\u{2026}").to_string(),
        Work::Downloading(progress) => format!(
            "{} \u{b7} {:.0} %",
            tr("own_downloading", "Downloading {{n}}").replace("{{n}}", latest),
            progress * 100.
        ),
        Work::Installing => tr("claw_installing", "Its installer is open").to_string(),
        Work::None if state.failed => {
            tr("claw_failed", "Something went wrong; press to try again").to_string()
        }
        Work::None if ready => {
            tr("claw_update", "{{n}} is out: press to update").replace("{{n}}", latest)
        }
        Work::None => tr("own_up_to_date", "Up to date").to_string(),
    };
    let installed = state.installed.as_ref().map_or("", |(_, version)| version);
    crate::big_picture::handheld::link_row(
        INTEL_DRIVER,
        "monitor",
        tr("intel_driver", "Intel graphics driver"),
        format!("{installed} \u{b7} {status}").into(),
        Handler::new(move |_, _| {
            if ready {
                intel_driver::install();
            } else {
                intel_driver::check(true);
            }
        }),
        overrides,
    )
}

/// Windows' updates: how many wait, and a press installs them, or restarts
/// when they need it.
fn windows_updates_row(
    state: &crate::services::windows_updates::State,
    overrides: Option<FocusOverrides>,
) -> AnyElement {
    use crate::services::windows_updates::{self, Work};
    let count = state.waiting.len();
    let of = |text: SharedString, index: usize, count: usize| {
        text.replace("{{n}}", &index.to_string())
            .replace("{{total}}", &count.to_string())
    };
    let status = match &state.work {
        Work::Checking => tr("own_checking", "Looking for updates\u{2026}").to_string(),
        Work::Starting => tr("windows_starting", "Windows asks for your permission").to_string(),
        Work::Running {
            installing: false,
            index,
            count,
        } => of(
            tr("windows_downloading", "Downloading {{n}} of {{total}}"),
            *index,
            *count,
        ),
        Work::Running { index, count, .. } => of(
            tr("windows_installing", "Installing {{n}} of {{total}}"),
            *index,
            *count,
        ),
        Work::None if state.failed => {
            tr("claw_failed", "Something went wrong; press to try again").to_string()
        }
        Work::None if count == 1 => format!(
            "{} \u{b7} {}",
            tr("windows_one", "1 update waits: press to install it"),
            state.waiting[0]
        ),
        Work::None if count > 1 => tr("windows_some", "{{n}} updates wait: press to install them")
            .replace("{{n}}", &count.to_string()),
        Work::None if state.restart => tr(
            "windows_restart",
            "Restart the device to finish: press for the power menu",
        )
        .to_string(),
        Work::None if state.optional > 0 => format!(
            "{} \u{b7} {}",
            tr("own_up_to_date", "Up to date"),
            tr("windows_optional", "{{n}} optional, in Windows' page")
                .replace("{{n}}", &state.optional.to_string())
        ),
        Work::None => tr("own_up_to_date", "Up to date").to_string(),
    };
    let restart = state.restart;
    crate::big_picture::handheld::link_row(
        WINDOWS_UPDATES,
        "fe-windows-logo",
        "Windows".into(),
        status.into(),
        Handler::new(move |_, cx| {
            if count > 0 {
                windows_updates::install();
            } else if restart {
                if let Some(root) = crate::big_picture::root() {
                    root.update(cx, |root, cx| root.handheld_open_power(cx));
                }
            } else {
                windows_updates::check(true);
            }
        }),
        overrides,
    )
}

/// How many things have an update, for the settings' list.
pub fn updates_ready(cx: &App) -> usize {
    use crate::services::{app_update, intel_driver, windows_updates};
    [
        matches!(app_update::phase(cx), app_update::Phase::Ready { .. }),
        intel_driver::state().update_ready(),
        !windows_updates::state().waiting.is_empty(),
    ]
    .into_iter()
    .filter(|ready| *ready)
    .count()
}

thread_local! {
    static UPDATES_READY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What has an update, for this frame.
pub fn note_updates(cx: &App) {
    UPDATES_READY.with(|ready| ready.set(updates_ready(cx)));
}

/// The focus overrides between the rows.
fn row_navigation(rows: &[Vec<String>]) -> HashMap<String, FocusOverrides> {
    let mut map = HashMap::new();
    for (r, row) in rows.iter().enumerate() {
        let previous = r.checked_sub(1).and_then(|p| rows.get(p));
        let next = rows.get(r + 1);
        for (c, id) in row.iter().enumerate() {
            let pick = |other: &Vec<String>| other[c.min(other.len() - 1)].clone();
            let mut o = FocusOverrides::new()
                .with(
                    FocusDirection::Up,
                    previous
                        .map(|p| FocusOverrideTarget::item(pick(p)))
                        .unwrap_or_else(header_return),
                )
                .with(
                    FocusDirection::Down,
                    next.map(|n| FocusOverrideTarget::item(pick(n)))
                        .unwrap_or(FocusOverrideTarget::Block),
                )
                .with(
                    FocusDirection::Right,
                    row.get(c + 1)
                        .map(|r| FocusOverrideTarget::item(r.clone()))
                        .unwrap_or(FocusOverrideTarget::Block),
                );
            if c > 0 {
                o = o.with(
                    FocusDirection::Left,
                    FocusOverrideTarget::item(row[c - 1].clone()),
                );
            }
            map.insert(id.clone(), o);
        }
    }
    map
}
