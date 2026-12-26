//! The button hints along the bottom: what A, B, X and Y do on the focused
//! item, read from the navigation every frame. Nothing here takes the
//! focus or the pointer.

use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    linear_color_stop, linear_gradient, px,
};

use crate::big_picture::components::bumper_badge::bumper_badge;
use crate::big_picture::nav;
use crate::big_picture::theme;
use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};

/// The bar's height: the pages end above it.
pub const HEIGHT: f32 = 56.;

thread_local! {
    /// What A does on an item, in the item's own word ("Play", "Pause"):
    /// the items say it as they are drawn.
    static VERBS: std::cell::RefCell<std::collections::HashMap<String, SharedString>> =
        std::cell::RefCell::new(Default::default());
}

/// A on this item does `verb` (shown in the bar while it has the focus).
pub fn verb(id: &str, verb: impl Into<SharedString>) {
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    let verb = verb.into();
    VERBS.with(|verbs| {
        let mut verbs = verbs.borrow_mut();
        // the pages come and go: the map stays small
        if verbs.len() > 512 {
            verbs.clear();
        }
        verbs.insert(id.to_string(), verb);
    });
}

/// A opens this item (a game's card).
pub fn opens(id: &str) {
    verb(id, text("hint_open", "Open"));
}

/// A flips this item (a switch).
pub fn toggles(id: &str) {
    verb(id, text("hint_toggle", "Toggle"));
}

thread_local! {
    static BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// B has somewhere to go back to inside the page (a panel's list).
pub fn back_within_page(available: bool) {
    BACK.with(|back| back.set(available));
}

thread_local! {
    static LAYER_BACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// B goes a step back inside the open window instead of closing it (said
/// by the window as it draws, as [`page_x`]).
pub fn back_within_layer() {
    LAYER_BACK.with(|back| back.set(true));
}

thread_local! {
    static PAGE_X: std::cell::RefCell<Option<SharedString>> =
        const { std::cell::RefCell::new(None) };
}

/// X does `label` on this page wherever the focus is (said by the page as
/// it draws; the bar forgets it once shown, so it goes with the page).
pub fn page_x(label: impl Into<SharedString>) {
    if crate::big_picture::handheld::enabled() {
        PAGE_X.with(|x| *x.borrow_mut() = Some(label.into()));
    }
}

fn verb_of(id: &str) -> Option<SharedString> {
    VERBS.with(|verbs| verbs.borrow().get(id).cloned())
}

fn text(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.{key}"), default)
}

fn hint(button: &'static str, label: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(theme::spacing(2.)))
        .child(bumper_badge(button, true))
        .child(
            div()
                .text_color(theme::white(0.72))
                .text_size(px(15.))
                .line_height(theme::normal_line_height(15.))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .child(label),
        )
}

/// The bar, over the bottom of the page. `can_go_back`: B leaves the page.
pub fn render(can_go_back: bool, on_menu: nav::Handler) -> AnyElement {
    let focused = nav::current_focus_id();
    let meta = focused
        .as_deref()
        .map(nav::item_actions_meta)
        .unwrap_or_default();
    // a layer over the page (a modal, a menu) closes with B
    let layered = nav::active_layer_id()
        .is_some_and(|layer| layer != hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID);
    let mut hints = Vec::new();
    if meta.has_press_y {
        hints.push(hint("Y", text("hint_more", "More")));
    } else if !layered {
        hints.push(hint("Y", text("hint_search", "Search")));
    }
    let page_x = PAGE_X.with(|x| x.borrow_mut().take());
    if meta.has_press_x {
        hints.push(hint("X", text("hint_options", "Options")));
    } else if let Some(label) = page_x.filter(|_| !layered) {
        hints.push(hint("X", label));
    }
    let layer_back = LAYER_BACK.with(|back| back.take());
    if layered && !layer_back {
        hints.push(hint("B", text("hint_close", "Close")));
    } else if layered || can_go_back || BACK.with(|back| back.get()) {
        hints.push(hint("B", text("hint_back", "Back")));
    }
    if meta.has_primary {
        let verb = focused
            .as_deref()
            .and_then(verb_of)
            .unwrap_or_else(|| text("hint_select", "Select"));
        hints.push(hint("A", verb));
    }
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(HEIGHT + 24.))
        .pt(px(24.))
        .flex()
        .items_center()
        .gap(px(theme::spacing(7.)))
        .px(px(theme::spacing(16.)))
        .bg(linear_gradient(
            0.,
            linear_color_stop(theme::shade(1.), 0.55),
            linear_color_stop(theme::shade(0.), 1.),
        ))
        .child(
            div()
                .id("handheld-hint-menu")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::spacing(2.)))
                .child(crate::big_picture::handheld::outline_badge("MENU"))
                .child(
                    div()
                        .text_color(theme::white(0.72))
                        .text_size(px(15.))
                        .line_height(theme::normal_line_height(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .whitespace_nowrap()
                        .child(text("hint_menu", "System and power")),
                )
                .on_click(move |_, window, cx| (on_menu.0)(window, cx)),
        )
        .children(crate::services::handheld_play::running().map(|game| {
            div()
                .id("handheld-hint-back-to-game")
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(theme::spacing(2.)))
                .child(crate::big_picture::handheld::outline_badge("VIEW"))
                .child(
                    div()
                        .truncate()
                        .max_w(px(330.))
                        .text_color(theme::white(0.92))
                        .text_size(px(15.))
                        .line_height(theme::normal_line_height(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            text("hint_back_to_game", "Back to {{game}}")
                                .replace("{{game}}", game.title()),
                        ),
                )
                .on_click(|_, _, cx| crate::services::handheld_play::go_back(cx))
        }))
        .child(div().flex_1())
        .children(hints)
        .into_any_element()
}
