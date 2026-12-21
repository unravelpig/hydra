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

use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div,
    px,
};
use hydra_bp_data::toast::ToastOptions;
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_system::{Disk, Gpu, RadioKind, Radios, SettingsPage, Volume};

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

fn read() -> SystemState {
    SystemState {
        requested: true,
        loaded: true,
        radios: hydra_system::radios(),
        volume: hydra_system::volume(),
        brightness: hydra_system::brightness(),
        disk: hydra_system::system_disk(),
        gpus: hydra_system::gpus(),
    }
}

fn store(state: SystemState, focus: bool, cx: &mut App) {
    let Some(root) = crate::big_picture::root() else {
        return;
    };
    root.update(cx, |root, cx| {
        let page = &mut root.pages.settings;
        // the tab was left meanwhile
        if !page.system.requested {
            return;
        }
        // (the handheld layout keeps the focus on the list of sections)
        if focus && !crate::big_picture::handheld::enabled() {
            page.pending_focus = Some(first_focus(&state).into());
        }
        page.system = state;
        cx.notify();
    });
}

/// Reads the tab's values (on its first showing).
pub fn load(_cx: &mut App) {
    crate::ui_thread::spawn("bp-settings-system", read, |state, cx| {
        store(state, true, cx)
    });
}

/// The tab's first item, once its readings are in.
fn first_focus(state: &SystemState) -> &'static str {
    if state.radios.wifi.is_some() {
        WIFI
    } else if state.radios.bluetooth.is_some() {
        BLUETOOTH
    } else {
        NETWORK_SETTINGS
    }
}

/// Shows `change` at once, runs `work` off the UI thread, then reads the
/// values again (a failure shows as a toast and the old value comes back).
fn apply(
    change: impl FnOnce(&mut SystemState),
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
    cx: &mut App,
) {
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |root, cx| {
            change(&mut root.pages.settings.system);
            cx.notify();
        });
    }
    crate::ui_thread::spawn(
        "bp-settings-system-apply",
        move || (work(), read()),
        |(result, state), cx| {
            if let Err(message) = result {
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
            store(state, false, cx);
        },
    );
}

/// Opens one of the system's own pages.
fn open(page: SettingsPage) -> Handler {
    Handler::new(move |_, cx| {
        apply(|_| {}, move || hydra_system::open_settings(page), cx);
    })
}

fn stepped(level: u8, delta: i16) -> u8 {
    (i16::from(level) + delta).clamp(0, 100) as u8
}

fn volume_step(delta: i16) -> Handler {
    Handler::new(move |_, cx| {
        let Some(root) = crate::big_picture::root() else {
            return;
        };
        let Some(volume) = root.read(cx).pages.settings.system.volume else {
            return;
        };
        let level = stepped(volume.level, delta);
        apply(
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
        let level = stepped(brightness, delta);
        apply(
            move |state| state.brightness = Some(level),
            move || hydra_system::set_brightness(level),
            cx,
        );
    })
}

/// A level's track: the filled part and the value.
fn track(level: u8, dimmed: bool) -> AnyElement {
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
                .rounded(px(4.))
                .bg(theme::white(0.12))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(gpui::relative(f32::from(level) / 100.))
                        .rounded(px(4.))
                        .bg(theme::white(if dimmed { 0.35 } else { 0.9 })),
                ),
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
        .child(track(level, dimmed))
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
    Updates,
    More,
}

impl Part {
    /// The part a settings tab shows.
    pub fn of(tab: &str) -> Part {
        match tab {
            "system-sound" => Part::Sound,
            "system-storage" => Part::Storage,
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
        Part::Storage => state
            .disk
            .filter(|disk| disk.total > 0)
            .map(|disk| size_label(disk.free)),
        Part::Sound => state.volume.map(|volume| {
            if volume.muted {
                tr("muted", "Muted").to_string()
            } else {
                format!("{}%", volume.level)
            }
        }),
        _ => None,
    }
}

/// A card around a control that is not a row of its own.
fn panel(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(theme::spacing(4.)))
        .w_full()
        .p(px(20.))
        .rounded(px(18.))
        .bg(theme::white(0.045))
        .border_1()
        .border_color(theme::white(0.07))
        .children(children)
        .into_any_element()
}

pub fn render(state: &SystemState, part: Part, _width: f32, window: &mut Window) -> AnyElement {
    use crate::big_picture::handheld::{link_row, switch_row};
    if !state.loaded {
        return div()
            .text_size(px(14.))
            .text_color(theme::text_secondary())
            .child(tr("loading", "Reading the system's settings…"))
            .into_any_element();
    }
    let gpu_id = |index: usize| format!("system-gpu-driver-{index}");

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
        Part::Storage => rows.push(row(&[STORAGE_SETTINGS])),
        Part::Updates => {
            for (index, gpu) in state.gpus.iter().enumerate() {
                if gpu.driver_page().is_some() {
                    rows.push(vec![gpu_id(index)]);
                }
            }
            rows.push(row(&[CHECK_UPDATES]));
            rows.push(row(&[HYDRA_UPDATES]));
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
        link_row(id, icon_name, title, description, open(page), overrides_of(id))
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
                    tr("networks_description", "The networks in range, and their passwords"),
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
                        tr("mute_description", "No sound from the device or its headphones"),
                        muted,
                        Handler::new(move |_, cx| {
                            let muted = !muted;
                            apply(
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
                    tr("sound_settings_description", "Speakers, headphones, the microphone"),
                    SettingsPage::Sound,
                ));
                items.push(link(
                    DISPLAY_SETTINGS,
                    "monitor",
                    tr("display_settings", "Resolution and refresh rate"),
                    tr("display_settings_description", "Also HDR, scaling and external screens"),
                    SettingsPage::Display,
                ));
            }
            Part::Storage => {
                if let Some(disk) = state.disk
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
                                    .child(tr("storage_free_of", "free of {{n}}").replace(
                                        "{{n}}",
                                        &size_label(disk.total),
                                    )),
                            )
                            .into_any_element(),
                        div()
                            .relative()
                            .w_full()
                            .h(px(8.))
                            .rounded(px(4.))
                            .bg(theme::white(0.12))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .bottom_0()
                                    .w(gpui::relative(fraction.clamp(0., 1.)))
                                    .rounded(px(4.))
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
                    tr("storage_settings_description", "What takes up the space, and how to free it"),
                    SettingsPage::Storage,
                ));
            }
            Part::Updates => {
                for (index, gpu) in state.gpus.iter().enumerate() {
                    let version = match &gpu.driver_date {
                        Some(date) => format!(
                            "{} {} · {date}",
                            tr("driver", "Driver"),
                            gpu.driver_version
                        ),
                        None => format!("{} {}", tr("driver", "Driver"), gpu.driver_version),
                    };
                    match gpu.driver_page() {
                        Some(page) => {
                            let id = gpu_id(index);
                            items.push(link_row(
                                &id,
                                "monitor",
                                gpu.name.clone().into(),
                                format!("{version} · {}", tr("driver_page", "Get the latest driver"))
                                    .into(),
                                Handler::new(move |_, cx| cx.open_url(page)),
                                overrides_of(&id),
                            ));
                        }
                        None => items.push(panel(vec![
                            detail(gpu.name.clone().into(), version),
                        ])),
                    }
                }
                items.push(link_row(
                    CHECK_UPDATES,
                    "fe-windows-logo",
                    tr("system_updates", "System"),
                    tr(
                        "system_updates_description",
                        "Security fixes, and the firmware and drivers the manufacturer ships",
                    ),
                    Handler::new(|_, cx| {
                        apply(|_| {}, hydra_system::check_system_updates, cx);
                    }),
                    overrides_of(CHECK_UPDATES),
                ));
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
                    tr("power_description", "Power mode, sleep and what drains the battery"),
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
