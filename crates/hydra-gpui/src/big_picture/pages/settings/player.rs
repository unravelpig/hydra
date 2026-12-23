//! The settings' pages about the player's own use of a handheld: the games
//! on the disk, the battery each takes, and the launcher's style.

use std::collections::HashMap;

use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use hydra_bp_nav::FocusOverrides;

use crate::big_picture::components::button::{Button, Size, Variant};
use crate::big_picture::components::dropdown_select::{DropdownOption, DropdownSelect};
use crate::big_picture::components::exact;
use crate::big_picture::handheld::{self, dialogs, looks, style};
use crate::big_picture::nav::{self, Handler, elements::FocusItem};
use crate::big_picture::theme;
use crate::services::battery_use;
use crate::services::game_space::{Removal, State};

pub const ACCENT: &str = "style-accent";
pub const BACKGROUND: &str = "style-background";

type Overrides = HashMap<String, FocusOverrides>;

fn tr(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.{key}"), default)
}

fn heading(title: SharedString, description: SharedString) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .pt(px(theme::spacing(4.)))
        .child(
            div()
                .text_size(px(20.))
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
        )
        .into_any_element()
}

fn redraw(cx: &mut gpui::App) {
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |_, cx| cx.notify());
    }
}

// ---- the disk ---------------------------------------------------------------

pub fn space_id(index: usize) -> String {
    format!("system-space-{index}")
}

/// The days since an ISO date.
fn days_since(date: &str) -> Option<i64> {
    let date = chrono::DateTime::parse_from_rfc3339(date).ok()?;
    Some(
        (chrono::Utc::now() - date.with_timezone(&chrono::Utc))
            .num_days()
            .max(0),
    )
}

pub fn space(state: &State, overrides: &Overrides) -> Vec<AnyElement> {
    let Some(entries) = &state.entries else {
        return vec![heading(
            tr("space_games", "Your games"),
            tr("space_measuring", "Measuring what each one takes\u{2026}"),
        )];
    };
    if entries.is_empty() {
        return Vec::new();
    }
    let mut items = vec![heading(
        tr("space_games", "Your games"),
        tr("space_games_description", "Press on one to free what it takes"),
    )];
    for (index, entry) in entries.iter().enumerate() {
        let days = entry.last_played.as_deref().and_then(days_since);
        let used = match days {
            _ if !entry.installed => tr("space_waiting", "Downloaded, not installed yet").to_string(),
            _ if entry.download => tr(
                "space_download",
                "What its download left: not needed to play",
            )
            .to_string(),
            None => tr("space_never", "Never played").to_string(),
            Some(days) => {
                let ago = tr("space_last", "Last played {{when}}")
                    .replace("{{when}}", &dialogs::ago_label(days));
                if days >= 60 {
                    format!("{ago} \u{b7} {}", tr("space_idle", "you could do without it"))
                } else {
                    ago
                }
            }
        };
        let press = if entry.removal == Removal::None {
            let key = entry.key.clone();
            let title = entry.title.clone();
            Handler::new(move |_, cx| {
                let Some((shop, object_id)) = key.split_once(':') else {
                    return;
                };
                let path = hydra_bp_data::helpers::game::game_details_path(
                    shop,
                    object_id,
                    Some(&title),
                );
                cx.defer(move |cx| {
                    crate::big_picture::navigate(&path, cx);
                });
            })
        } else {
            let entry = entry.clone();
            Handler::new(move |_, cx| dialogs::remove(entry.clone(), cx))
        };
        let id = space_id(index);
        items.push(handheld::link_row(
            &id,
            if entry.download {
                "download-simple"
            } else {
                "game-controller"
            },
            format!("{} \u{b7} {}", entry.title, dialogs::size_label(entry.bytes)).into(),
            used.into(),
            press,
            overrides.get(&id).cloned(),
        ));
    }
    items
}

// ---- the battery ------------------------------------------------------------

pub fn battery_id(index: usize) -> String {
    format!("system-battery-game-{index}")
}

/// The games whose use is known: the key, the title and the use.
pub fn battery_games() -> Vec<(String, String, battery_use::Use)> {
    let library = crate::big_picture::library::games();
    battery_use::all()
        .into_iter()
        .filter_map(|(key, used)| {
            let game = library.iter().find(|game| game.id() == key)?;
            Some((key, game.title().to_string(), used))
        })
        .take(20)
        .collect()
}

pub fn battery(overrides: &Overrides) -> Vec<AnyElement> {
    let mut items = Vec::new();
    let games = battery_games();
    if let Some(battery) = crate::services::system_status::get().battery {
        // the last game played tells more than the system's guess
        let library = crate::big_picture::library::games();
        let last = games
            .iter()
            .filter_map(|(key, title, used)| {
                let game = library.iter().find(|game| game.id() == key)?;
                Some((game.str("lastTimePlayed")?.to_string(), title, used))
            })
            .max_by(|a, b| a.0.cmp(&b.0));
        let line = if battery.plugged {
            tr("battery_plugged", "On the charger").to_string()
        } else if let Some((_, title, used)) = last
            && let Some(minutes) = used.minutes_for(battery.percent)
        {
            tr("battery_left_with", "About {{n}} left with {{game}}")
                .replace("{{n}}", &battery_use::time_label(minutes))
                .replace("{{game}}", title)
        } else if let Some(minutes) = battery.minutes_left {
            tr("battery_left", "About {{n}} left like this")
                .replace("{{n}}", &battery_use::time_label(minutes))
        } else {
            tr("battery_on", "On battery").to_string()
        };
        items.push(super::system::panel(vec![
            div()
                .flex()
                .items_end()
                .gap(px(theme::spacing(3.)))
                .child(
                    div()
                        .text_size(px(40.))
                        .line_height(px(44.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::white(1.))
                        .child(format!("{} %", battery.percent)),
                )
                .child(
                    div()
                        .pb(px(6.))
                        .text_size(px(17.))
                        .text_color(theme::white(0.7))
                        .child(line),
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
                        .w(gpui::relative(f32::from(battery.percent) / 100.))
                        .rounded(px(crate::big_picture::theme::corner(4.)))
                        .bg(if battery.percent <= 15 {
                            theme::error()
                        } else {
                            handheld::accent()
                        }),
                )
                .into_any_element(),
        ]));
    }
    items.push(heading(
        tr("battery_games", "What each game takes"),
        if games.is_empty() {
            tr(
                "battery_none",
                "It fills as you play off the charger: a quarter of an hour of each game is enough",
            )
        } else {
            tr(
                "battery_games_description",
                "Measured while you play. A game's Options \u{203a} Performance lowers it",
            )
        },
    ));
    for (index, (key, title, used)) in games.into_iter().enumerate() {
        let (Some(rate), Some(full)) = (used.per_hour(), used.minutes_for(100)) else {
            continue;
        };
        let id = battery_id(index);
        let open_title = title.clone();
        items.push(handheld::link_row(
            &id,
            "battery-medium",
            title.into(),
            tr("battery_rate", "{{time}} on a full battery \u{b7} {{n}} % an hour")
                .replace("{{time}}", &battery_use::time_label(full))
                .replace("{{n}}", &format!("{rate:.0}"))
                .into(),
            Handler::new(move |_, cx| {
                let Some((shop, object_id)) = key.split_once(':') else {
                    return;
                };
                let path = hydra_bp_data::helpers::game::game_details_path(
                    shop,
                    object_id,
                    Some(&open_title),
                );
                cx.defer(move |cx| {
                    crate::big_picture::navigate(&path, cx);
                });
            }),
            overrides.get(&id).cloned(),
        ));
    }
    items
}

// ---- the style --------------------------------------------------------------

fn row_id(row: &str, what: &str) -> String {
    format!("style-row-{row}-{what}")
}

/// Home's rows, in the player's order.
fn home_rows() -> Vec<(&'static str, bool)> {
    style::rows()
}

pub fn home_row_ids() -> Vec<Vec<String>> {
    home_rows()
        .iter()
        .map(|(row, _)| vec![row_id(row, "up"), row_id(row, "down"), row_id(row, "show")])
        .collect()
}

const LOOKS_PER_ROW: usize = 4;

fn look_id(id: &str) -> String {
    format!("style-look-{id}")
}

/// The looks' ids, by rows.
pub fn look_ids() -> Vec<Vec<String>> {
    looks::LOOKS
        .chunks(LOOKS_PER_ROW)
        .map(|row| row.iter().map(|look| look_id(look.id)).collect())
        .collect()
}

/// A look: a little screen of it, and its name.
fn look_card(look: &'static looks::Look, width: f32, overrides: &Overrides) -> AnyElement {
    use gpui::{InteractiveElement as _, prelude::FluentBuilder as _};
    let id = look_id(look.id);
    let chosen = style::look().id == look.id;
    let tone = |(r, g, b): (u8, u8, u8), a: f32| crate::theme::rgba8(r, g, b, a);
    let corner = |r: f32| px(r * look.corners);
    let bar = |w: f32, h: f32, color: gpui::Rgba| {
        div().flex_none().w(px(w)).h(px(h)).rounded(corner(h / 2.)).bg(color)
    };
    let press = Handler::new(move |_, cx| {
        style::set_look(look);
        // (heard at once, whatever the press sounds like)
        nav::audio::play(nav::audio::Cue::Launch);
        redraw(cx);
    });
    let screen = div()
        .flex()
        .flex_col()
        .justify_between()
        .w_full()
        .h(px(96.))
        .p(px(11.))
        .rounded(corner(12.))
        .bg(tone(look.background, 1.))
        .border_1()
        .border_color(tone(look.ink, 0.22))
        .child(
            div()
                .flex()
                .gap(px(5.))
                .child(bar(34., 9., tone(look.ink, 0.95)))
                .child(bar(22., 9., tone(look.ink, 0.25)))
                .child(bar(22., 9., tone(look.ink, 0.25))),
        )
        .child(div().flex().gap(px(6.)).children((0..4).map(|index| {
            div()
                .flex_1()
                .h(px(38.))
                .rounded(corner(6.))
                .bg(tone(look.ink, if index == 0 { 0.34 } else { 0.13 }))
        })))
        .child(bar(58., 6., tone(look.accent, 1.)));
    let visible = nav::is_focus_visible(&id);
    let mut item = FocusItem::new(id.clone()).primary(press.clone()).on_click(press);
    if let Some(overrides) = overrides.get(&id) {
        item = item.navigation_overrides(overrides.clone());
    }
    item.wrap(
        div()
            .id(SharedString::from(id))
            .relative()
            .flex()
            .flex_col()
            .gap(px(9.))
            .w(px(width))
            .p(px(9.))
            .rounded(px(theme::corner(18.)))
            .bg(theme::white(if chosen { 0.12 } else { 0.045 }))
            .border_1()
            .border_color(if chosen {
                handheld::accent()
            } else {
                theme::white(0.07)
            })
            .child(screen)
            .child(
                div()
                    .px(px(3.))
                    .truncate()
                    .text_size(px(15.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::white(if chosen { 1. } else { 0.75 }))
                    .child(tr(&format!("look_{}", look.id), look.name)),
            )
            .when(visible, |d| {
                d.child(crate::big_picture::components::outline(
                    3.,
                    2.,
                    18.,
                    theme::white(1.),
                ))
            }),
    )
    .into_any_element()
}

fn tone_select(
    id: &'static str,
    label: SharedString,
    tones: &'static [style::Tone],
    of_look: (u8, u8, u8),
    chosen: &'static str,
    set: fn(&str),
    overrides: &Overrides,
    width: f32,
    window: &mut Window,
) -> AnyElement {
    let swatch = move |(r, g, b): (u8, u8, u8)| {
        let color = crate::theme::rgba8(r, g, b, 1.);
        move || {
            div()
                .flex_none()
                .size(px(20.))
                .rounded(theme::pill())
                .bg(color)
                .border_1()
                .border_color(theme::white(0.35))
                .into_any_element()
        }
    };
    let options = std::iter::once(
        DropdownOption::new(style::OF_LOOK, tr("tone_look", "The theme's own"))
            .icon_element(swatch(of_look)),
    )
    .chain(tones.iter().map(|(tone, name, color)| {
        DropdownOption::new(*tone, tr(&format!("tone_{tone}"), name)).icon_element(swatch(*color))
    }))
    .collect();
    let mut select = DropdownSelect::new(id, chosen, options, move |value, _, cx| {
        set(value);
        redraw(cx);
    })
    .label(label)
    .width(width);
    if let Some(overrides) = overrides.get(id) {
        select = select.navigation_overrides(overrides.clone());
    }
    select.render(window)
}

pub fn style_page(overrides: &Overrides, width: f32, window: &mut Window) -> Vec<AnyElement> {
    // (no section card around these)
    let width = width + super::CARD_INSET;
    let card = (width - 12. * (LOOKS_PER_ROW as f32 - 1.)) / LOOKS_PER_ROW as f32;
    let looks = looks::LOOKS.chunks(LOOKS_PER_ROW).map(|row| {
        div()
            .flex()
            .gap(px(12.))
            .children(row.iter().map(|look| look_card(look, card, overrides)))
            .into_any_element()
    });
    let mut items: Vec<AnyElement> = std::iter::once(heading(
        tr("style_looks", "Theme"),
        tr("style_looks_description", "Colours, shapes, lettering and sounds"),
    ))
    .chain(looks)
    .collect();
    items.extend([
        tone_select(
            ACCENT,
            tr("style_accent", "Accent colour"),
            &style::ACCENTS,
            style::look().accent,
            style::accent_id(),
            style::set_accent,
            overrides,
            width,
            window,
        ),
        tone_select(
            BACKGROUND,
            tr("style_background", "Background"),
            &style::BACKGROUNDS,
            style::look().background,
            style::background_id(),
            style::set_background,
            overrides,
            width,
            window,
        ),
        heading(
            tr("style_rows", "Home's rows"),
            tr("style_rows_description", "Their order, and which ones show"),
        ),
    ]);
    let rows = home_rows();
    let last = rows.len().saturating_sub(1);
    for (index, (row, shown)) in rows.iter().copied().enumerate() {
        let name = style::ROWS
            .iter()
            .find(|(id, _)| *id == row)
            .map_or(row, |(_, name)| name);
        let mut button = |what: &str, icon: &'static str, fade: bool, press: Handler| {
            let id = row_id(row, what);
            let mut button = Button::new(id.clone(), "")
                .size(Size::Icon)
                .variant(Variant::Secondary)
                .icon(icon, 22.)
                .on_click(press);
            button.label = None;
            if let Some(overrides) = overrides.get(&id) {
                button = button.navigation_overrides(overrides.clone());
            }
            div()
                .opacity(if fade { 0.35 } else { 1. })
                .child(button.render(window))
        };
        let step = move |by: isize| {
            Handler::new(move |_, cx| {
                style::move_row(row, by);
                redraw(cx);
            })
        };
        let up = button("up", "caret-up", index == 0, step(-1));
        let down = button("down", "caret-down", index == last, step(1));
        let show = button(
            "show",
            if shown { "eye" } else { "eye-closed" },
            false,
            Handler::new(move |_, cx| {
                style::toggle_row(row);
                redraw(cx);
            }),
        );
        items.push(
            div()
                .flex()
                .items_center()
                .gap(px(theme::spacing(3.)))
                .w_full()
                .px(px(20.))
                .py(px(12.))
                .rounded(px(crate::big_picture::theme::corner(18.)))
                .bg(theme::white(0.045))
                .border_1()
                .border_color(theme::white(0.07))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(19.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::white(if shown { 1. } else { 0.45 }))
                        .child(exact(name)),
                )
                .child(up)
                .child(down)
                .child(show)
                .into_any_element(),
        );
    }
    items
}
