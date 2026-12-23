//! The handheld layout's navigation: the main pages as tabs along the top
//! (LB / RB step them), in place of the sidebar, and the profile at the
//! end of the header.
//!
//! The bumpers step the tabs from any page (on a page under a main one, from
//! the main page it was opened from), while nothing is open over it;
//! the pages' own tab rows (the library's, the settings') move to the
//! triggers, see [`inner_tab_buttons`].

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, div, prelude::*, px,
};
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};

use crate::big_picture::app::BigPicture;
use crate::big_picture::components::icon;
use crate::big_picture::nav::{
    self, Handler,
    elements::FocusItem,
    input::{Listen, PadButton},
    layout as ids,
};
use crate::big_picture::theme;

/// A main page: its tab's focus id, its path, its translation key and the
/// English label.
pub struct Tab {
    pub id: &'static str,
    pub path: &'static str,
    key: &'static str,
    label: &'static str,
}

pub const TABS: [Tab; 5] = [
    Tab {
        id: "handheld-tab-home",
        path: "/",
        key: "handheld_tab_home",
        label: "Home",
    },
    Tab {
        id: "handheld-tab-library",
        path: "/library",
        key: "handheld_tab_library",
        label: "Library",
    },
    Tab {
        id: "handheld-tab-catalogue",
        path: "/catalogue",
        key: "handheld_tab_catalogue",
        label: "Store",
    },
    Tab {
        id: "handheld-tab-downloads",
        path: "/downloads",
        key: "handheld_tab_downloads",
        label: "Downloads",
    },
    Tab {
        id: "handheld-tab-settings",
        path: "/settings",
        key: "handheld_tab_settings",
        label: "Settings",
    },
];

pub const PROFILE_ID: &str = "handheld-profile";
/// How far the bar sits under the screen's top edge.
pub const TOP_INSET: f32 = 12.;
const BACK_ID: &str = "handheld-back";

/// The buttons that step a page's own tab row: the bumpers, or the triggers
/// in the handheld layout (where the bumpers step the main pages).
pub fn inner_tab_buttons() -> (PadButton, PadButton) {
    if super::enabled() {
        (PadButton::LeftTrigger, PadButton::RightTrigger)
    } else {
        (PadButton::LeftBumper, PadButton::RightBumper)
    }
}

/// The names of [`inner_tab_buttons`], for their badges.
pub fn inner_tab_labels() -> (&'static str, &'static str) {
    if super::enabled() {
        ("LT", "RT")
    } else {
        ("LB", "RB")
    }
}

/// The main page last shown: the bumpers step from it on the pages under it.
static LAST_TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The tab of `pathname`, if it is a main page.
fn tab_index(pathname: &str) -> Option<usize> {
    let pathname = ids::normalize_big_picture_pathname(pathname);
    TABS.iter().position(|tab| tab.path == pathname)
}

impl BigPicture {
    /// Opens the power menu.
    pub(in crate::big_picture) fn handheld_open_power(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.power.is_none() {
            self.sidebar.power =
                Some(crate::big_picture::layout::power_menu::PowerMenuState::new());
        }
        cx.notify();
    }

    /// LB / RB: the previous or the next main page.
    fn handheld_step_tab(&mut self, delta: isize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.keyboard.is_open()
            || nav::active_layer_id().as_deref() != Some(ids::BIG_PICTURE_APP_LAYER_ID)
        {
            return;
        }
        // under a main page (a game's page...), the steps start from the
        // main page last shown
        let here = tab_index(self.pathname());
        let index =
            here.unwrap_or_else(|| LAST_TAB.load(std::sync::atomic::Ordering::Relaxed));
        // (past either end: back to that main page, when it isn't shown)
        let next = (index as isize + delta).clamp(0, TABS.len() as isize - 1);
        if here == Some(next as usize) {
            return;
        }
        nav::audio::play(nav::audio::Cue::Scroll);
        // the focus on a tab moves along with the page: its ring stays on
        // the tab shown
        let on_tab = nav::current_focus_id()
            .is_some_and(|id| TABS.iter().any(|tab| tab.id == id));
        self.navigate(TABS[next as usize].path, false, cx);
        if on_tab {
            nav::request_focus_when_available(TABS[next as usize].id, window);
        }
        cx.notify();
    }

    /// The tabs: a back arrow on the pages under the main ones, then
    /// LB, the tabs, RB.
    pub(in crate::big_picture) fn render_handheld_tabs(
        &mut self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let pathname = self.pathname().to_string();
        let active = tab_index(&pathname);

        // the bar remembers the tab shown, not the one last focused before
        // the page changed: up from a page lands on it
        if let Some(index) = active {
            LAST_TAB.store(index, std::sync::atomic::Ordering::Relaxed);
            let header = ids::BIG_PICTURE_HEADER_REGION_ID;
            let focus = nav::current_focus_id();
            let on_tab = focus
                .as_deref()
                .is_some_and(|id| TABS.iter().any(|tab| tab.id == id));
            let remembered = nav::last_focused_in_region(header);
            if !on_tab
                && remembered
                    .as_deref()
                    .is_some_and(|id| TABS.iter().any(|tab| tab.id == id) && id != TABS[index].id)
            {
                nav::set_last_focused_in_region(header, TABS[index].id);
            }
        }

        // the bumpers, on every page (the pages' own tabs take the triggers)
        {
            for (key, button, delta) in [
                ("handheld-tabs-lb", PadButton::LeftBumper, -1isize),
                ("handheld-tabs-rb", PadButton::RightBumper, 1),
            ] {
                let this = this.clone();
                nav::input::listen(
                    key,
                    Listen::Button(button),
                    Handler::new(move |window, cx| {
                        let _ =
                            this.update(cx, |root, cx| root.handheld_step_tab(delta, window, cx));
                    }),
                );
            }
        }
        // Y: the search, where the focused item has no use for Y
        {
            let search = this.clone();
            nav::input::listen(
                "handheld-search",
                Listen::Button(PadButton::Y),
                Handler::new(move |_, cx| {
                    let free = nav::current_focus_id()
                        .as_deref()
                        .map(nav::item_actions_meta)
                        .is_none_or(|meta| !meta.has_press_y);
                    if free
                        && nav::active_layer_id().as_deref()
                            == Some(ids::BIG_PICTURE_APP_LAYER_ID)
                    {
                        let _ = search.update(cx, |root, cx| root.store_search_open(cx));
                    }
                }),
            );
        }
        // View (Select): back to the game that runs
        nav::input::listen(
            "handheld-back-to-game",
            Listen::Button(PadButton::Back),
            Handler::new(|_, cx| {
                if nav::active_layer_id().as_deref() == Some(ids::BIG_PICTURE_APP_LAYER_ID)
                    && crate::services::handheld_play::running().is_some()
                {
                    crate::services::handheld_play::go_back(cx);
                }
            }),
        );
        // Start: the power menu
        {
            let this = this.clone();
            nav::input::listen(
                "handheld-start",
                Listen::Button(PadButton::Start),
                Handler::new(move |_, cx| {
                    let _ = this.update(cx, |root, cx| {
                        if nav::active_layer_id().as_deref() == Some(ids::BIG_PICTURE_APP_LAYER_ID)
                        {
                            root.handheld_open_power(cx);
                        }
                    });
                }),
            );
        }

        let ring = || {
            div()
                .absolute()
                .top(px(-4.))
                .left(px(-4.))
                .right(px(-4.))
                .bottom(px(-4.))
                .rounded(crate::big_picture::theme::pill())
                .border(px(2.))
                .border_color(theme::white(0.9))
        };

        // the back arrow, where there is no tab to say where we are
        let back = (active.is_none() && self.router.can_go_back()).then(|| {
            let go_back = {
                let this = this.clone();
                Handler::new(move |_, cx| {
                    let _ = this.update(cx, |root, cx| root.go(-1, cx));
                })
            };
            FocusItem::new(BACK_ID)
                .primary(go_back.clone())
                .on_click(go_back)
                .navigation_overrides(
                    FocusOverrides::new().with(FocusDirection::Left, FocusOverrideTarget::Block),
                )
                .wrap(
                    div()
                        .id(BACK_ID)
                        .relative()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(40.))
                        .rounded(crate::big_picture::theme::pill())
                        .bg(theme::white(0.12))
                        .child(icon("arrow-left-bold", 20., theme::white(1.)))
                        .when(nav::is_focus_visible(BACK_ID), |d| d.child(ring())),
                )
                .into_any_element()
        });

        let tabs: Vec<AnyElement> = TABS
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let selected = active == Some(index);
                let go = {
                    let this = this.clone();
                    let path = tab.path;
                    Handler::new(move |_, cx| {
                        let _ = this.update(cx, |root, cx| {
                            if ids::normalize_big_picture_pathname(root.pathname()) != path {
                                root.navigate(path, false, cx);
                            }
                        });
                    })
                };
                let label: SharedString =
                    crate::app::tr_or(&format!("big_picture.{}", tab.key), tab.label);
                let mut overrides = FocusOverrides::new();
                if index == 0 {
                    overrides.set(
                        FocusDirection::Left,
                        Some(if back.is_some() {
                            FocusOverrideTarget::item(BACK_ID)
                        } else {
                            FocusOverrideTarget::Block
                        }),
                    );
                }
                FocusItem::new(tab.id)
                    .label(label.to_string())
                    .primary(go.clone())
                    .on_click(go)
                    .navigation_overrides(overrides)
                    .wrap(
                        div()
                            .id(tab.id)
                            .relative()
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(40.))
                            .px(px(theme::spacing(4.)))
                            .rounded(crate::big_picture::theme::pill())
                            .text_size(px(17.))
                            .line_height(theme::normal_line_height(17.))
                            .font_weight(FontWeight::BOLD)
                            .whitespace_nowrap()
                            .map(|d| {
                                if selected {
                                    d.bg(theme::white(0.96)).text_color(theme::background())
                                } else {
                                    d.text_color(theme::white(0.62))
                                }
                            })
                            .child(label)
                            .when(nav::is_focus_visible(tab.id), |d| d.child(ring())),
                    )
                    .into_any_element()
            })
            .collect();

        let badge = |label: &'static str| {
            div()
                .flex_none()
                .child(crate::big_picture::handheld::outline_badge(label))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::spacing(1.5)))
            .children(back.map(|back| div().mr(px(theme::spacing(2.5))).child(back)))
            .child(badge("LB").mr(px(theme::spacing(2.))))
            .children(tabs)
            .child(badge("RB").ml(px(theme::spacing(2.))))
            .into_any_element()
    }

    /// The end of the header: the notifications' bell, then the profile
    /// (the user's page, or the sign-in window).
    pub(in crate::big_picture) fn render_handheld_profile(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::big_picture::nav::layout::BIG_PICTURE_SIDEBAR_NOTIFICATIONS_ID as BELL_ID;
        let this = cx.entity().downgrade();
        let open = Handler::new(move |_, cx| {
            let _ = this.update(cx, |root, cx| {
                let user_id = crate::app::session(cx).read(cx).user_id.to_string();
                if user_id.is_empty() {
                    crate::services::auth::sign_in(cx);
                } else {
                    root.navigate(&format!("/profile/{user_id}"), false, cx);
                }
            });
        });
        let bell = {
            let this = cx.entity().downgrade();
            Handler::new(move |_, cx| {
                let _ = this.update(cx, |root, cx| {
                    let open = root.sidebar.notifications.open;
                    root.notifications_set_open(!open, cx);
                });
            })
        };
        // the dropdown is the sidebar's portal: here it hangs under the bell
        let dropdown = self.render_notifications_dropdown(window, cx);
        self.portals.extend(dropdown);
        let unread = self.sidebar.notifications.unread_count();

        // the user's picture, once it has loaded
        let avatar_url = crate::app::session(cx)
            .read(cx)
            .details
            .as_ref()
            .and_then(|d| d.get("profileImageUrl"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let avatar_px = (40. * window.scale_factor()).ceil() as u32;
        let avatar = avatar_url.as_ref().and_then(|url| {
            self.sidebar
                .avatar
                .set_wanted(std::collections::HashSet::from([url.clone()]));
            self.sidebar.avatar.request(
                url,
                crate::images::Recipe::ChromiumSquare { px: avatar_px },
                avatar_px,
            );
            self.sidebar.avatar.get(url).map(|art| art.image.clone())
        });

        let ring = || {
            div()
                .absolute()
                .top(px(-4.))
                .left(px(-4.))
                .right(px(-4.))
                .bottom(px(-4.))
                .rounded(crate::big_picture::theme::pill())
                .border(px(2.))
                .border_color(theme::white(0.9))
        };
        super::hints::verb(
            BELL_ID,
            crate::app::tr_or("big_picture.hint_notifications", "Notifications"),
        );
        let bell_visible = nav::is_focus_visible(BELL_ID);
        let bell = FocusItem::new(BELL_ID)
            .label("Notifications")
            .navigation_overrides(
                FocusOverrides::new()
                    .with(
                        FocusDirection::Left,
                        FocusOverrideTarget::item(
                            crate::big_picture::layout::header::HEADER_SEARCH_INPUT_ID,
                        ),
                    )
                    .with(FocusDirection::Right, FocusOverrideTarget::item(PROFILE_ID)),
            )
            .primary(bell.clone())
            .on_click(bell)
            .wrap(
                div()
                    .id(BELL_ID)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .ml(px(theme::spacing(4.)))
                    .size(px(40.))
                    .rounded(crate::big_picture::theme::pill())
                    .bg(theme::white(0.12))
                    .child(icon("bell", 20., theme::white(1.)))
                    .when(unread > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(1.))
                                .right(px(1.))
                                .size(px(11.))
                                .rounded(crate::big_picture::theme::pill())
                                .border(px(2.))
                                .border_color(theme::shade(1.))
                                .bg(crate::big_picture::handheld::accent()),
                        )
                    })
                    .when(bell_visible, |d| d.child(ring())),
            );
        let visible = nav::is_focus_visible(PROFILE_ID);
        let profile = FocusItem::new(PROFILE_ID)
            .primary(open.clone())
            .on_click(open)
            .navigation_overrides(
                FocusOverrides::new()
                    .with(FocusDirection::Left, FocusOverrideTarget::item(BELL_ID))
                    .with(FocusDirection::Right, FocusOverrideTarget::Block),
            )
            .wrap(
                div()
                    .id(PROFILE_ID)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .ml(px(theme::spacing(3.)))
                    .size(px(40.))
                    .rounded(crate::big_picture::theme::pill())
                    .bg(theme::white(0.12))
                    .map(|d| match avatar {
                        Some(image) => d.child(
                            gpui::img(gpui::ImageSource::Render(image))
                                .size(px(40.))
                                .rounded(crate::big_picture::theme::pill())
                                .object_fit(gpui::ObjectFit::Cover),
                        ),
                        None => d.child(icon("user", 20., theme::white(1.))),
                    })
                    .when(visible, |d| d.child(ring())),
            );
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(bell)
            .child(profile)
            .into_any_element()
    }
}

thread_local! {
    static SCROLLED: std::cell::RefCell<(&'static str, f32)> =
        const { std::cell::RefCell::new(("", 0.)) };
}

/// A page tells how far it has scrolled under the bar (`page`: the start
/// of its pathname).
pub fn scrolled(page: &'static str, y: f32) {
    SCROLLED.with(|s| *s.borrow_mut() = (page, y));
}

/// How solid the bar's backing is, 0 to 1: the page at `pathname` has
/// scrolled its content under the tabs.
pub fn solid(pathname: &str) -> f32 {
    SCROLLED.with(|s| {
        let (page, y) = *s.borrow();
        // (Home's own path is every path's start)
        let here = if page == "/" {
            pathname == "/" || pathname.starts_with("/home")
        } else {
            !page.is_empty() && pathname.starts_with(page)
        };
        if here {
            (y / 48.).clamp(0., 1.)
        } else {
            0.
        }
    })
}
