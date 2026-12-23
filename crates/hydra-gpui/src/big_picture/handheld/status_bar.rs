//! The status bar: the running download, the network, the battery and the
//! clock, at the right end of the header. Nothing in it takes the focus.

use gpui::{AnyElement, App, FontWeight, IntoElement, ParentElement, Styled, div, px};
use hydra_system::{Battery, Link};

use crate::big_picture::components::icon;
use crate::big_picture::theme;
use crate::services::download_indicator::{self, Phase};

const ICON: f32 = 22.;
const TEXT: f32 = 16.;

fn label(text: String) -> gpui::Div {
    div()
        .text_color(theme::white(1.))
        .text_size(px(TEXT))
        .line_height(theme::normal_line_height(TEXT))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .child(text)
}

fn link_icon(link: &Link) -> &'static str {
    match link {
        Link::Offline => "wifi-slash",
        Link::Wired => "globe",
        Link::Wifi { bars, .. } => match bars {
            0 | 1 => "wifi-low",
            2 => "wifi-medium",
            _ => "wifi-high",
        },
    }
}

fn battery_icon(battery: &Battery) -> &'static str {
    if battery.plugged {
        return "battery-charging";
    }
    match battery.percent {
        0..=20 => "battery-low",
        21..=50 => "battery-medium",
        51..=85 => "battery-high",
        _ => "battery-full",
    }
}

/// The running download: a ring-less pill with its progress.
fn download(cx: &App) -> Option<AnyElement> {
    let state = download_indicator::entity(cx)?.read(cx).shown();
    let text = match state.phase {
        Phase::Idle => return None,
        Phase::Paused => crate::big_picture::components::exact("Paused").to_string(),
        Phase::Preparing | Phase::Downloading | Phase::Extracting => match state.progress {
            Some(progress) => format!("{:.0} %", (progress * 100.).clamp(0., 100.)),
            None => "…".into(),
        },
    };
    // the game being downloaded, by name
    let title = crate::big_picture::library::with_store(|store| {
        store
            .download_library()
            .iter()
            .find(|game| hydra_core::library::is_downloading(game))
            .map(|game| game.title().to_string())
    });
    let text = match title {
        Some(title) => {
            let short: String = title.chars().take(14).collect();
            let short = if short.len() < title.len() {
                format!("{}…", short.trim_end())
            } else {
                short
            };
            format!("{short} · {text}")
        }
        None => text,
    };
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::spacing(2.)))
            .h(px(34.))
            .px(px(theme::spacing(3.)))
            .rounded(crate::big_picture::theme::pill())
            .bg(theme::white(0.12))
            .child(icon(
                "download-simple-bold",
                18.,
                crate::big_picture::handheld::accent(),
            ))
            .child(label(text).text_size(px(14.)))
            .into_any_element(),
    )
}

/// The bar. `cx` is read for the downloads only.
pub fn render(cx: &App) -> AnyElement {
    let status = crate::services::system_status::get();
    let low = status
        .battery
        .is_some_and(|battery| !battery.plugged && battery.percent <= 15);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::spacing(3.5)))
        .pl(px(theme::spacing(4.)))
        .children(download(cx))
        .child(icon(
            link_icon(&status.link),
            ICON,
            theme::white(if status.link == Link::Offline {
                0.5
            } else {
                1.
            }),
        ))
        .children(
            status
                .bluetooth
                .then(|| icon("bluetooth", ICON, theme::white(1.))),
        )
        .children(status.battery.map(|battery| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::spacing(1.5)))
                .child(icon(
                    battery_icon(&battery),
                    ICON + 2.,
                    if low {
                        theme::error()
                    } else {
                        theme::white(1.)
                    },
                ))
                .child(label(format!("{}%", battery.percent)))
        }))
        .child(label(crate::services::system_status::clock()))
        .into_any_element()
}
