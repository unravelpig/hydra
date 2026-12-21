//! The Big Picture settings tab: Startup (launch in Big Picture, open it on
//! the library), Audio (navigation sounds), Input (the virtual keyboard)
//! and Diagnostics (the overlay and its position). Local preferences only.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, Window, div, px};
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use serde_json::{Map, Value};

use super::section::{settings_section, text};
use crate::big_picture::components::checkbox::Checkbox;
use crate::big_picture::components::dropdown_select::{DropdownOption, DropdownSelect};
use crate::big_picture::nav::{self, elements::Group, layout as nav_ids};
use crate::big_picture::theme;

/// The checkboxes' focus ids.
pub const LAUNCH_IN_BIG_PICTURE: &str = "launch-in-big-picture";
const LAUNCH_TO_LIBRARY_PAGE: &str = "launch-to-library-page";
const XBOX_MODE_HOME: &str = "xbox-mode-home-app";
const ENABLE_SOUNDS: &str = "enable-big-picture-sounds";
pub const ENABLE_VIRTUAL_KEYBOARD: &str = "enable-virtual-keyboard";
const ENABLE_DIAGNOSTICS: &str = "enable-diagnostics";
const POSITION_SELECT_ID: &str = "big-picture-diagnostics-position-select";
const HANDHELD_SELECT_ID: &str = "big-picture-handheld-layout-select";

fn set(key: &'static str, value: Value, cx: &mut gpui::App) {
    let mut patch = Map::new();
    patch.insert(key.into(), value);
    // the shell's preferences service, then a redraw
    crate::services::prefs::update(patch, cx);
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |_, cx| cx.notify());
    }
}

fn item(id: &str) -> FocusOverrideTarget {
    FocusOverrideTarget::item(id)
}

fn checkbox(
    id: &'static str,
    label: &str,
    checked: bool,
    up: FocusOverrideTarget,
    down: FocusOverrideTarget,
    key: &'static str,
) -> AnyElement {
    Checkbox::new(id, checked)
        .label(crate::app::tr(&format!("big_picture.{label}")))
        .block(true)
        .navigation_overrides(
            FocusOverrides::new()
                .with(FocusDirection::Up, up)
                .with(FocusDirection::Down, down),
        )
        .on_change(move |checked, _, cx| set(key, Value::Bool(checked), cx))
        .render()
}

fn group(region: &'static str, items: Vec<AnyElement>) -> AnyElement {
    Group::vertical(region).scope(|| {
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(theme::spacing(2.)))
            .child(nav::elements::region_probe(region))
            .children(items)
            .into_any_element()
    })
}

/// The Big Picture tab.
pub fn render(width: f32, window: &mut Window) -> AnyElement {
    let prefs = crate::app::preferences();
    let flag =
        |key: &str, default: bool| prefs.get(key).and_then(Value::as_bool).unwrap_or(default);
    let launch_in = flag("launchInBigPicture", false);
    let to_library = prefs
        .get("bigPictureLaunchToLibraryPage")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| flag("launchToLibraryPage", false));
    let sounds = flag("bigPictureSoundsEnabled", true);
    let keyboard = flag("bigPictureVirtualKeyboardEnabled", true);
    let diagnostics = flag("bigPictureDiagnosticsEnabled", false);
    let position = prefs
        .get("bigPictureDiagnosticsPosition")
        .and_then(Value::as_str)
        .unwrap_or("bottom-center")
        .to_string();
    let header = FocusOverrideTarget::Region {
        region_id: nav_ids::BIG_PICTURE_HEADER_REGION_ID.into(),
        entry_direction: Some(FocusDirection::Down),
        initial_focus_id: None,
        prefer_remembered_focus: None,
    };

    // Windows with Xbox mode only: Hydra as the mode's home app
    let home_status = crate::services::fse_home::status();
    let home_shown = home_status != hydra_fse::Status::Unsupported;
    let after_library = if home_shown {
        XBOX_MODE_HOME
    } else {
        ENABLE_SOUNDS
    };
    let before_sounds = if home_shown {
        XBOX_MODE_HOME
    } else {
        LAUNCH_TO_LIBRARY_PAGE
    };

    let mut startup_items = vec![
        checkbox(
            LAUNCH_IN_BIG_PICTURE,
            "settings_launch_in_big_picture",
            launch_in,
            header,
            item(LAUNCH_TO_LIBRARY_PAGE),
            "launchInBigPicture",
        ),
        checkbox(
            LAUNCH_TO_LIBRARY_PAGE,
            "settings_launch_big_picture_in_library_page",
            to_library,
            item(LAUNCH_IN_BIG_PICTURE),
            item(after_library),
            "bigPictureLaunchToLibraryPage",
        ),
    ];
    if home_shown {
        startup_items.push(
            Checkbox::new(XBOX_MODE_HOME, home_status.is_registered())
                .label(crate::app::tr_or(
                    "big_picture.settings_xbox_mode_home",
                    "Use Hydra as the Xbox mode home app",
                ))
                .secondary_text(crate::app::tr_or(
                    "big_picture.settings_xbox_mode_home_description",
                    "Windows starts Hydra in Big Picture instead of the Xbox app. Windows asks for administrator permission once.",
                ))
                .block(true)
                .disabled(crate::services::fse_home::busy())
                .navigation_overrides(
                    FocusOverrides::new()
                        .with(FocusDirection::Up, item(LAUNCH_TO_LIBRARY_PAGE))
                        .with(FocusDirection::Down, item(ENABLE_SOUNDS)),
                )
                .on_change(|checked, _, cx| crate::services::fse_home::set(checked, cx))
                .render(),
        );
    }
    let startup = group("big-picture-startup-section-region", startup_items);
    let audio = group(
        "big-picture-audio-section-region",
        vec![checkbox(
            ENABLE_SOUNDS,
            "settings_enable_big_picture_sounds",
            sounds,
            item(before_sounds),
            item(ENABLE_VIRTUAL_KEYBOARD),
            "bigPictureSoundsEnabled",
        )],
    );
    let input = group(
        "big-picture-section-region",
        vec![checkbox(
            ENABLE_VIRTUAL_KEYBOARD,
            "settings_enable_virtual_keyboard",
            keyboard,
            item(ENABLE_SOUNDS),
            item(ENABLE_DIAGNOSTICS),
            "bigPictureVirtualKeyboardEnabled",
        )],
    );
    let mut diagnostics_items = vec![checkbox(
        ENABLE_DIAGNOSTICS,
        "settings_enable_diagnostics",
        diagnostics,
        item(ENABLE_VIRTUAL_KEYBOARD),
        if diagnostics {
            item(POSITION_SELECT_ID)
        } else {
            item(HANDHELD_SELECT_ID)
        },
        "bigPictureDiagnosticsEnabled",
    )];
    // the position select is always there, disabled while diagnostics are
    // off (`bigPictureDiagnosticsEnabled`), with its label
    {
        let options: Vec<DropdownOption> = [
            "top-left",
            "top-center",
            "top-right",
            "bottom-left",
            "bottom-center",
            "bottom-right",
        ]
        .iter()
        .map(|p| {
            DropdownOption::new(
                *p,
                crate::app::tr(&format!(
                    "big_picture.settings_diagnostics_position_{}",
                    p.replace('-', "_")
                )),
            )
        })
        .collect();
        diagnostics_items.push(
            DropdownSelect::new(POSITION_SELECT_ID, position, options, |value, _, cx| {
                set(
                    "bigPictureDiagnosticsPosition",
                    Value::String(value.to_string()),
                    cx,
                )
            })
            .label(crate::app::tr("big_picture.settings_diagnostics_position"))
            .disabled(!diagnostics)
            .width(width)
            .navigation_overrides(
                FocusOverrides::new()
                    .with(FocusDirection::Up, item(ENABLE_DIAGNOSTICS))
                    .with(FocusDirection::Down, item(HANDHELD_SELECT_ID)),
            )
            .render(window),
        );
    }
    let diagnostics_group = group("big-picture-diagnostics-section-region", diagnostics_items);

    // the handheld layout: automatic (a device with a battery), on or off
    let handheld = {
        use crate::big_picture::handheld::{self, Mode};
        let options: Vec<DropdownOption> = Mode::ALL
            .iter()
            .map(|mode| {
                let (key, default) = match mode {
                    Mode::Auto => ("auto", "Automatic (on for devices with a battery)"),
                    Mode::On => ("on", "On"),
                    Mode::Off => ("off", "Off"),
                };
                DropdownOption::new(
                    mode.as_str(),
                    crate::app::tr_or(
                        &format!("big_picture.settings_handheld_layout_{key}"),
                        default,
                    ),
                )
            })
            .collect();
        let select = DropdownSelect::new(
            HANDHELD_SELECT_ID,
            handheld::mode().as_str().to_string(),
            options,
            |value, _, cx| {
                set(
                    handheld::PREFERENCE_KEY,
                    Value::String(value.to_string()),
                    cx,
                )
            },
        )
        .width(width)
        .navigation_overrides(
            FocusOverrides::new()
                .with(
                    FocusDirection::Up,
                    if diagnostics {
                        item(POSITION_SELECT_ID)
                    } else {
                        item(ENABLE_DIAGNOSTICS)
                    },
                )
                .with(FocusDirection::Down, FocusOverrideTarget::Block),
        )
        .render(window);
        group("big-picture-handheld-section-region", vec![select])
    };

    let section = |title: &str, description: &str, content: AnyElement| {
        settings_section(
            &crate::app::tr(&format!("big_picture.{title}")),
            text(&crate::app::tr(&format!("big_picture.{description}"))),
            Some(content),
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(theme::spacing(8.)))
        .w_full()
        .child(section(
            "settings_startup_section_title",
            "settings_startup_section_description",
            startup,
        ))
        .child(section(
            "settings_audio_section_title",
            "settings_audio_section_description",
            audio,
        ))
        .child(section(
            "settings_input_section_title",
            "settings_input_section_description",
            input,
        ))
        .child(section(
            "settings_diagnostics_section_title",
            "settings_diagnostics_section_description",
            diagnostics_group,
        ))
        .child(settings_section(
            &crate::app::tr_or("big_picture.settings_handheld_section_title", "Handheld"),
            text(&crate::app::tr_or(
                "big_picture.settings_handheld_section_description",
                "A layout for small screens held in the hands: battery, network and clock in the header, button hints along the bottom, denser pages and a System tab in these settings.",
            )),
            Some(handheld),
        ))
        .into_any_element()
}
