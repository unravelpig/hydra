//! The game settings' performance tab (the handheld layout): the game's own
//! profile (`services::game_profile`), set while it runs.

use gpui::{
    AnyElement, IntoElement, ParentElement, SharedString, Styled, Window, div, px,
};
use hydra_core::library::LibraryGame;

use super::{Flow, settings_section};
use crate::big_picture::components::dropdown_select::{DropdownOption, DropdownSelect};
use crate::big_picture::nav::{self, elements::Group};
use crate::big_picture::theme;
use crate::services::game_profile;

/// The tab's first control.
pub(super) const PRIMARY_CONTROL_ID: &str = "game-performance-settings-size";
const REGION: &str = "game-performance-settings-tab";
/// The choice that leaves things as they are.
const AS_IS: &str = "";

fn tr(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.{key}"), default)
}

/// Whether the device has something to set.
pub(super) fn available() -> bool {
    crate::big_picture::handheld::enabled()
        && hydra_system::display::sizes().len() > 1
}

fn redraw(cx: &mut gpui::App) {
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |_, cx| cx.notify());
    }
}

pub(super) fn render(
    game: &LibraryGame,
    width: f32,
    top: f32,
    window: &mut Window,
) -> AnyElement {
    let key = game.id().to_string();
    let profile = game_profile::get(&key);
    let width = width - theme::spacing(12.);
    let mut flow = Flow::new(top + theme::spacing(6.));
    let as_is = || DropdownOption::new(AS_IS, tr("profile_as_is", "As the console is set"));

    let sizes = hydra_system::display::sizes();
    let size = (sizes.len() > 1).then(|| {
        let mut options = vec![as_is()];
        options.extend(
            sizes
                .iter()
                .map(|(w, h)| DropdownOption::new(format!("{w}x{h}"), format!("{w} \u{d7} {h}"))),
        );
        let key = key.clone();
        (
            tr("profile_size", "Resolution"),
            tr(
                "profile_size_description",
                "A lower one gives more frames and more battery; the screen goes back when the game ends",
            ),
            DropdownSelect::new(
                PRIMARY_CONTROL_ID,
                profile
                    .size
                    .map(|(w, h)| format!("{w}x{h}"))
                    .unwrap_or_default(),
                options,
                move |value, _, cx| {
                    let size = value
                        .split_once('x')
                        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                    game_profile::change(&key, |profile| profile.size = size);
                    redraw(cx);
                },
            ),
        )
    });
    Group::vertical(REGION).generated().scope(|| {
        let mut sections: Vec<AnyElement> = Vec::new();
        for (title, description, select) in size {
            if !sections.is_empty() {
                flow.advance(theme::spacing(6.));
            }
            let select = select.width(width).render(window);
            sections.push(
                settings_section(title, description, width, &mut flow, 44., select, window)
                    .into_any_element(),
            );
        }
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(theme::spacing(6.)))
            .w_full()
            .min_w_0()
            .p(px(theme::spacing(6.)))
            .child(nav::elements::region_probe(REGION))
            .children(sections)
            .into_any_element()
    })
}
