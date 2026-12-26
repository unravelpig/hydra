//! The root of the Big Picture window: the app layer, the shell region
//! (sidebar | content), the content region (header over the routed page),
//! and the bridges (history, state, input mode, auto-scroll, audio) that
//! hang off it.
//!
//! The sidebar, the header and the pages are parts of this one view: GPUI
//! builds the whole tree in this render, in tree order, so the focus items
//! register in that order.

use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
    Styled, Subscription, Window, div, prelude::*, px,
};
use hydra_bp_nav::history::NavigationType as HistoryNavigationType;
use hydra_bp_nav::input_mode::InputMode;
use hydra_bp_nav::{FocusDirection, FocusOverrides};

use super::layout::{self, header::HeaderState, sidebar::SidebarState};
use super::nav::{self, elements::Group, elements::Layer, layout as ids};
use super::pages;
use super::router::{NavigationType, Route, Router};
use super::theme;

pub struct BigPicture {
    pub(super) router: Router,
    pub(super) root_focus: FocusHandle,
    pub(super) sidebar: SidebarState,
    pub(super) header: HeaderState,
    pub(super) pages: pages::Pages,
    /// What this render put in portals: built in tree order, drawn over the
    /// app.
    pub(super) portals: Vec<AnyElement>,
    /// The on-screen keyboard.
    pub(super) keyboard: super::components::virtual_keyboard::VirtualKeyboardState,
    /// The system's touch keyboard, for taps on a handheld.
    pub(super) touch_keyboard: super::components::touch_keyboard::TouchKeyboard,
    /// The toast host and its store.
    pub(super) toast: super::components::toast::ToastHost,
    /// The pathname whose entry focus hasn't landed yet.
    pending_route_focus: Option<String>,
    /// The location key the history bridge last recorded.
    history_key: Option<String>,
    /// The session was seen signed in (the notification count was fetched
    /// with the account).
    signed_in_seen: bool,
    /// Its window (analytics' screens).
    window: gpui::WindowId,
    _subs: Vec<Subscription>,
}

impl Drop for BigPicture {
    fn drop(&mut self) {
        nav::cursor::release();
    }
}

impl BigPicture {
    pub fn new(path: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        nav::reset();
        let router = Router::new(path);
        let pathname = router.location().pathname.clone();
        let this = cx.entity().downgrade();
        let root_focus = cx.focus_handle();
        // one entry back, for the back action; Escape in a text field blurs it
        nav::with(|state| {
            state.pathname = pathname.clone();
            state.input.go_back = Some(nav::Handler::new({
                let this = this.clone();
                move |_, cx| {
                    let _ = this.update(cx, |root, cx| root.go(-1, cx));
                }
            }));
            state.input.blur_editable = Some(nav::Handler::new({
                let root_focus = root_focus.clone();
                move |window, cx| window.focus(&root_focus, cx)
            }));
        });
        let mut subs = vec![
            cx.observe_window_activation(window, |_, window, cx| {
                nav::input::window_activation_changed(window);
                nav::gamepad::window_active(window.is_window_active());
                cx.notify();
            }),
            // the session (avatar, name, notification count) and the
            // preferences redraw the shell
            cx.observe(&crate::app::session(cx), |root, session, cx| {
                // the dropdown's first fetch needs the account: once the
                // session is signed in, fetch the count again
                let signed_in = session.read(cx).signed_in;
                let sync = session.read(cx).unread_notifications;
                if signed_in && !root.signed_in_seen {
                    root.signed_in_seen = true;
                    root.notifications_refresh(cx);
                } else if root.sidebar.notifications.seen_sync != Some(sync) {
                    // the count changed: fetch the list again
                    root.notifications_refresh(cx);
                }
                root.sidebar.notifications.seen_sync = Some(sync);
                cx.notify();
            }),
        ];
        // the download packets (the downloads page's stats, the sidebar's
        // status line)
        if let Some(downloads) = crate::services::downloads::state(cx) {
            subs.push(cx.observe(&downloads, |_, _, cx| cx.notify()));
        }
        if let Some(updates) = crate::services::achievements::updates(cx) {
            subs.push(cx.observe(&updates, |root, updates, cx| {
                if let Some((shop, id, list)) = updates.read(cx).last.as_ref()
                    && root.pages.achievements_updated(shop, id, list)
                {
                    cx.notify();
                }
            }));
        }
        let mut root = BigPicture {
            sidebar: SidebarState::new(cx),
            header: HeaderState::new(cx),
            pages: pages::Pages::new(this, window, cx),
            portals: Vec::new(),
            keyboard: Default::default(),
            touch_keyboard: Default::default(),
            toast: Default::default(),
            router,
            root_focus,
            pending_route_focus: Some(pathname),
            history_key: None,
            signed_in_seen: false,
            window: window.window_handle().window_id(),
            _subs: subs,
        };
        root.location_changed(cx);
        // the notifications dropdown's first fetch
        root.notifications_refresh(cx);
        root
    }

    pub fn pathname(&self) -> &str {
        &self.router.location().pathname
    }

    pub fn search(&self) -> &str {
        &self.router.location().search
    }

    pub fn route(&self) -> Route {
        self.router.location().route()
    }

    /// The library reloaded.
    pub fn library_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Opens `path`, as a push or in place of the current entry.
    pub fn navigate(&mut self, path: &str, replace: bool, cx: &mut Context<Self>) {
        self.router.navigate(path, replace);
        self.location_changed(cx);
    }

    /// Moves `delta` entries back or forward in the history.
    pub fn go(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.router.go(delta) {
            self.location_changed(cx);
        }
    }

    /// The location changed: the navigation history records it, and a new
    /// pathname waits for its entry focus.
    fn location_changed(&mut self, cx: &mut Context<Self>) {
        let location = self.router.location().clone();
        let navigation_type = match self.router.navigation_type {
            NavigationType::Pop => HistoryNavigationType::Pop,
            NavigationType::Push => HistoryNavigationType::Push,
            NavigationType::Replace => HistoryNavigationType::Replace,
        };
        let pathname_changed = nav::with(|state| {
            let changed = state.pathname != location.pathname;
            state.pathname = location.pathname.clone();
            // the history records each location key once
            if self.history_key.as_deref() != Some(location.key.as_str()) {
                state.history.apply_location(
                    &location.key,
                    &location.pathname,
                    navigation_type,
                    "",
                );
            }
            changed
        });
        self.history_key = Some(location.key.clone());
        crate::services::analytics::show(
            self.window,
            crate::analytics_names::big_picture_route(&location.route()),
            &location.pathname,
        );
        if pathname_changed {
            self.pending_route_focus = Some(location.pathname.clone());
        }
        self.pages.location_changed(&location, cx);
        cx.notify();
    }

    pub(super) fn clear_pending_route_focus(&mut self) {
        self.pending_route_focus = None;
    }

    /// The route's entry focus hasn't landed yet (a page's own focus effect
    /// that must come after it waits).
    pub fn route_focus_pending(&self) -> bool {
        self.pending_route_focus.as_deref() == Some(self.pathname())
    }

    /// Once the page's entry region exists, the focus enters it (from the
    /// right, not at the remembered item).
    fn focus_route_entry(&mut self, window: &mut Window) {
        let pathname = self.pathname().to_string();
        if self.pending_route_focus.as_deref() != Some(pathname.as_str()) {
            return;
        }
        let Some(region) = ids::get_big_picture_content_entry_region_id_from_pathname(&pathname)
        else {
            return;
        };
        if !nav::has_region(region) {
            return;
        }
        if nav::set_focus_region(region, FocusDirection::Right, Some(false), window).is_some() {
            self.pending_route_focus = None;
        }
    }

    /// `dump <file>` of the test script.
    pub fn dev_dump(&mut self, window: &mut Window, cx: &mut Context<Self>) -> String {
        let mut json: serde_json::Value = serde_json::from_str(&nav::dump()).unwrap_or_default();
        let session = crate::app::session(cx).read(cx);
        json["shell"] = serde_json::json!({
            "signedIn": session.signed_in,
            "notificationCount": self.sidebar.notifications.unread_count(),
            "sessionNotificationCount": session.unread_notifications,
            "apiLoggedIn": crate::app::api().is_logged_in(),
            "sidebarExpanded": self.sidebar.expanded(window),
            "headerSearchOpen": self.header_search_open(),
            "libraryGames": super::library::games().len(),
            "pathname": self.pathname(),
            "search": self.search(),
        });
        serde_json::to_string_pretty(&json).unwrap_or_default()
    }
}

impl Render for BigPicture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::handheld::refresh();
        super::handheld::cover_screen(window);
        nav::begin_drawing();
        super::dev::perf_begin();
        nav::touch::tick(window);
        let navigation_revision = nav::revision();
        if window.focused(cx).is_none() {
            window.focus(&self.root_focus, cx);
        }
        self.focus_route_entry(window);
        self.notifications_effects(window);
        self.keyboard_effects(window, cx);
        self.header_effects(window, cx);
        self.sidebar_search_effects(window, cx);
        // the navigation sounds play in gamepad mode, when enabled
        let sounds = crate::app::shared_preferences()
            .as_deref()
            .and_then(|preferences| preferences.get("bigPictureSoundsEnabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        nav::audio::set_enabled(sounds && nav::input_mode() == InputMode::Gamepad);
        nav::sync_os_cursor(
            window.is_window_active() || super::dev::input_always_active(),
            cx,
        );

        let pathname = self.pathname().to_string();
        // left from the content goes to the sidebar item of the page
        let left_target = match ids::get_big_picture_game_route_match(&pathname) {
            Some(game) => {
                ids::get_big_picture_sidebar_library_game_focus_id(&game.shop, &game.object_id)
            }
            None => ids::get_big_picture_sidebar_item_id_from_pathname(&pathname, layout::IS_DEV)
                .unwrap_or(ids::sidebar_item_ids::LIBRARY)
                .to_string(),
        };
        // the handheld layout has no sidebar: its navigation is the tabs
        // along the top
        let handheld_layout = super::handheld::enabled();
        let content_overrides = FocusOverrides::new().with(
            FocusDirection::Left,
            if handheld_layout {
                hydra_bp_nav::FocusOverrideTarget::Block
            } else {
                nav::get_item_focus_target(&left_target)
            },
        );
        let route = self.route();
        self.portals.clear();
        let mut keyboard_dock = None;

        let app = Layer::new(ids::BIG_PICTURE_APP_LAYER_ID)
            .root_region(ids::BIG_PICTURE_SHELL_REGION_ID)
            .initial_focus_region(ids::BIG_PICTURE_CONTENT_REGION_ID)
            .scope(|| {
                Group::horizontal(ids::BIG_PICTURE_SHELL_REGION_ID)
                    .auto_scroll_mode(hydra_bp_nav::FocusAutoScrollMode::Auto)
                    .scope(|| {
                        // the sidebar is built first (its focus items
                        // register first); it is drawn last, over the content
                        let (sidebar, overlay) = if handheld_layout {
                            // the power menu is the sidebar's portal
                            let power_menu = self.render_power_menu(window, cx);
                            self.portals.extend(power_menu);
                            (None, None)
                        } else {
                            let (sidebar, overlay) = self.render_sidebar(window, cx);
                            (Some(sidebar), Some(overlay))
                        };
                        let content = Group::vertical(ids::BIG_PICTURE_CONTENT_REGION_ID)
                            .navigation_overrides(content_overrides)
                            .scope(|| {
                                let header = self.render_header(window, cx);
                                let page = self.pages.render(&route, window, cx);
                                // handhelds: the button hints along the bottom
                                let handheld = super::handheld::enabled();
                                let hints = handheld.then(|| {
                                    let this = cx.entity().downgrade();
                                    let menu = nav::Handler::new(move |_, cx| {
                                        let _ = this
                                            .update(cx, |root, cx| root.handheld_open_power(cx));
                                    });
                                    super::handheld::hints::render(self.router.can_go_back(), menu)
                                });
                                // the on-screen keyboard after the
                                // content; its dock is drawn over the shell
                                let (dock, keyboard_spacer) =
                                    self.render_virtual_keyboard(window, cx);
                                keyboard_dock = dock;
                                let touch_room = self.touch_keyboard_room(window);
                                // the page modals: over the page, under
                                // the header and the sidebar
                                if handheld_layout {
                                    super::handheld::dialogs::render(window);
                                }
                                let layer = super::components::modal::take_layer_portals();
                                let viewport = window.viewport_size();
                                let layer = (!layer.is_empty()).then(|| {
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left(px(-layout::sidebar::spacer()))
                                        .w(viewport.width)
                                        // (centred over the keyboard)
                                        .h(viewport.height - px(self.touch_keyboard_height(window)))
                                        .children(layer)
                                });
                                // the handheld bar is wide and solid: the
                                // modals go over it
                                let (under, over) = if handheld {
                                    (None, layer)
                                } else {
                                    (layer, None)
                                };
                                // the content column
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .child(nav::elements::region_probe(
                                        ids::BIG_PICTURE_CONTENT_REGION_ID,
                                    ))
                                    // the page, under the header
                                    .child(
                                        div()
                                            .flex_1()
                                            .w_full()
                                            .min_w_0()
                                            .min_h_0()
                                            .overflow_hidden()
                                            .pt(px(theme::HEADER_HEIGHT))
                                            .when(handheld, |d| {
                                                d.pt(px(theme::HEADER_HEIGHT
                                                    + super::handheld::top_bar::TOP_INSET))
                                                    // (a keyboard is over the hints: the page
                                                    // ends where it begins)
                                                    .pb(px(
                                                        if keyboard_spacer.is_some()
                                                            || touch_room.is_some()
                                                        {
                                                            0.
                                                        } else {
                                                            super::handheld::hints::HEIGHT
                                                        },
                                                    ))
                                            })
                                            .children(page),
                                    )
                                    .children(hints)
                                    .children(under)
                                    // the dock's place in the avoiding mode
                                    .children(keyboard_spacer)
                                    .children(
                                        touch_room
                                            .map(|room| div().flex_none().w_full().h(px(room))),
                                    )
                                    // the header, over the page
                                    .child(header)
                                    .children(over)
                            });
                        // the shell row
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .w_full()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(nav::elements::region_probe(
                                ids::BIG_PICTURE_SHELL_REGION_ID,
                            ))
                            // the collapsed sidebar's place
                            .child(div().flex_none().w(px(layout::sidebar::spacer())))
                            .child(content)
                            // the drawer's overlay, then the sidebar over
                            // it
                            .children(overlay)
                            .children(sidebar)
                    })
            });
        // the toasts, under the keyboard
        let toast = self.render_toast_host(window, cx);
        // the navigation diagnostics, over the rest
        let diagnostics = self.render_diagnostics(window, cx);

        // the window's root
        div()
            .id("big-picture")
            .track_focus(&self.root_focus)
            // the on-screen keyboard sees key and pointer presses first
            .capture_key_down(cx.listener(|root, event, window, cx| {
                if root.keyboard_key_down(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_any_mouse_down(cx.listener(
                |root, event: &gpui::MouseDownEvent, window, cx| {
                    root.keyboard_pointer_down(event.position, window, cx);
                },
            ))
            .on_key_down(|event, window, cx| {
                if nav::input::key_down(event, window, cx) {
                    cx.stop_propagation();
                }
            })
            .on_key_up(|event, window, cx| nav::input::key_up(event, window, cx))
            .on_modifiers_changed(|event, window, cx| {
                nav::input::modifiers_changed(event, window, cx)
            })
            .on_mouse_move(|event, window, _| {
                // (the focus does not follow a finger that moves the page)
                if !nav::touch::dragging() {
                    nav::input::pointer_activity(event.position, window)
                }
            })
            .capture_any_mouse_down(|event, window, _| {
                nav::input::pointer_activity(event.position, window)
            })
            .on_scroll_wheel(|event, window, _| {
                nav::input::pointer_activity(event.position, window)
            })
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .overflow_hidden()
            // (the handheld layout's theme shows behind a keyboard)
            .bg(if super::handheld::enabled() {
                theme::background()
            } else {
                crate::theme::hex(theme::WINDOW_BACKGROUND)
            })
            .map(theme::root_font)
            // the default text: 14px, the body colour
            .text_size(px(14.))
            .line_height(theme::normal_line_height(14.))
            .text_color(crate::theme::hex(crate::theme::BODY))
            // first: its listeners come before every element's
            .child(nav::touch::listeners())
            .child(app)
            .children(std::mem::take(&mut self.portals))
            .children(toast)
            // over the viewers, their modals and the toasts, which are window
            // portals (deferred, priority 2)
            .children(keyboard_dock.map(|dock| gpui::deferred(dock).priority(3)))
            .children(cloud_gift_modal(window, cx))
            .children(diagnostics)
            .child(nav::elements::commit_probe(navigation_revision))
            .child(nav::touch::guard())
            .children(super::dev::perf_end())
    }
}

/// The main app's gift overlay, drawn over this window's app while a gift
/// shows, with the modal's navigation layer: Accept first, the buyer's
/// profile above it, Decide later below; B does nothing.
fn cloud_gift_modal(window: &mut Window, cx: &mut Context<BigPicture>) -> Option<AnyElement> {
    use crate::big_picture::nav::Handler;
    use crate::big_picture::nav::elements::{FocusItem, Group, Layer};
    use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
    if !crate::cloud_gift::bp_shown(cx) {
        return None;
    }
    use crate::cloud_gift::BP_MESSAGE as MESSAGE;
    use crate::cloud_gift::{BP_ACCEPT as ACCEPT, BP_BUYER as BUYER, BP_LATER as LATER};
    use hydra_bp_nav::screen_actions::ScreenActionDefinition;
    let overlay = crate::cloud_gift::entity(cx)?;
    const REGION: &str = "big-picture-cloud-gift-modal-content";
    // once the reveal is complete the items are focusable (Accept keeps
    // the initial focus; `steal_focus_on_appear` lands on it after the
    // reveal anyway)
    let revealed = crate::cloud_gift::bp_revealed(cx);
    let has_message = crate::cloud_gift::bp_has_message(cx);
    let mut actions = hydra_bp_nav::screen_actions::ScreenActions::default();
    actions.press.b = Some(ScreenActionDefinition::Handler(Handler::new(|_, _| {})));
    // the focused message card scrolls 96px a step, then lets the focus go
    if has_message && nav::current_focus_id().as_deref() == Some(MESSAGE) {
        let step = |down: bool| {
            Handler::new(move |window, cx| {
                if !crate::cloud_gift::bp_scroll_message(down, cx) {
                    nav::move_focus(
                        if down {
                            FocusDirection::Down
                        } else {
                            FocusDirection::Up
                        },
                        window,
                    );
                }
            })
        };
        actions.direction.down = Some(ScreenActionDefinition::Handler(step(true)));
        actions.direction.up = Some(ScreenActionDefinition::Handler(step(false)));
    }
    nav::screen_actions("big-picture-cloud-gift-modal", actions);
    let item = |id: &'static str,
                up: Option<&'static str>,
                down: Option<&'static str>,
                press: Option<Handler>| {
        let mut overrides = FocusOverrides::new();
        overrides.set(FocusDirection::Up, up.map(FocusOverrideTarget::item));
        overrides.set(FocusDirection::Down, down.map(FocusOverrideTarget::item));
        let item = FocusItem::new(id)
            .navigation_overrides(overrides)
            .focusable(revealed || id == ACCEPT);
        match press {
            Some(press) => item.primary(press),
            None => item,
        }
        .wrap(div().id(id).size(px(1.)))
    };
    let focus = nav::elements::without_region(|| {
        Layer::new("big-picture-cloud-gift-modal-layer")
            .root_region(REGION)
            .initial_focus(ACCEPT)
            .scope(|| {
                Group::vertical(REGION).scope(|| {
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .flex()
                        .flex_col()
                        .child(nav::elements::region_probe(REGION))
                        .children(has_message.then(|| item(MESSAGE, None, Some(BUYER), None)))
                        .child(item(
                            BUYER,
                            has_message.then_some(MESSAGE),
                            Some(ACCEPT),
                            Some(Handler::new(|_, cx| crate::cloud_gift::bp_open_buyer(cx))),
                        ))
                        .child(item(
                            ACCEPT,
                            Some(BUYER),
                            Some(LATER),
                            Some(Handler::new(|_, cx| {
                                if crate::cloud_gift::bp_revealed(cx) {
                                    crate::cloud_gift::bp_accept(cx);
                                }
                            })),
                        ))
                        .child(item(
                            LATER,
                            Some(ACCEPT),
                            None,
                            Some(Handler::new(|_, cx| crate::cloud_gift::bp_decide_later(cx))),
                        ))
                })
            })
    });
    let size = window.viewport_size();
    Some(
        gpui::deferred(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(size.width)
                .h(size.height)
                .child(overlay)
                .child(focus),
        )
        .priority(5)
        .into_any_element(),
    )
}

#[allow(dead_code)]
fn _any(_: AnyElement) {}
