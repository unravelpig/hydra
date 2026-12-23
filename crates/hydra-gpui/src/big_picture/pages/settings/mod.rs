//! The settings page: the settings tabs (the `settings` look of `Tabs`
//! between LB / RB badges; the bumpers step them) over the selected
//! section, with the page's fade-in and the tab panels' cross-fade.
//!
//! Motion: the page fades in over 240ms ease-out; a tab change fades the
//! panel out (180ms ease-out), then the next one in. The new panel's first
//! item takes the focus a frame after it mounts.
//!
//! The Screenshots tab always shows: Hydra has no feature list yet.

mod account_privacy;
mod bigpicture;
mod compatibility;
mod content;
mod downloads;
mod emulation;
mod general;
mod integrations;
mod language_modal;
mod notifications;
mod player;
mod screenshots;
mod section;
mod system;

use std::time::Instant;

use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, prelude::*, px,
};

use crate::big_picture::app::BigPicture;
use crate::big_picture::components::bumper_badge;
use crate::big_picture::components::tabs::{Tabs, TabsItem, Variant as TabsVariant};
use crate::big_picture::motion::{Tween, ease_out};
use crate::big_picture::nav::{
    self, Handler,
    elements::Group,
    input::Listen,
    layout as nav_ids,
};
use crate::big_picture::pages::library::art;
use crate::big_picture::theme;

/// The page's scroll box (the test script's `scroll page`).
const SCROLL_ID: &str = "page";
/// The handheld list of sections' own scroll box.
const LIST_SCROLL_ID: &str = "settings-list";

/// The handheld layout: the tabs are a list at the left of the panel.
const NAV_REGION_ID: &str = "settings-handheld-nav-region";
const PANEL_REGION_ID: &str = "settings-handheld-panel-region";
const NAV_PREFIX: &str = "settings-nav-";
const NAV_WIDTH: f32 = 300.;
/// A section card's padding and border, both sides.
const CARD_INSET: f32 = 46.;
const NAV_GAP: f32 = 48.;

fn nav_id(tab: &str) -> String {
    format!("{NAV_PREFIX}{tab}")
}

fn nav_icon(tab: &str) -> &'static str {
    match tab {
        "general" => "gear",
        "system-connections" => "wifi-high",
        "system-sound" => "speaker-high",
        "system-storage" => "hard-drives",
        "system-battery" => "battery-high",
        "system-style" => "sparkle",
        "system-updates" => "arrows-clockwise",
        "system-more" => "game-controller",
        "downloads" => "download-simple",
        "notifications" => "bell",
        "content" => "eye",
        "screenshots" => "image",
        "big-picture" => "game-controller",
        "emulation" => "puzzle-piece",
        "integrations" => "plug",
        "compatibility" => "check-circle",
        _ => "user",
    }
}

/// Every settings tab, in order.
const ALL_TABS: &[(&str, &str)] = &[
    // the device's own settings (the handheld layout)
    ("system-connections", "Connections"),
    ("system-sound", "Sound and display"),
    ("system-storage", "Storage"),
    ("system-battery", "Battery"),
    ("system-style", "Your style"),
    ("system-updates", "Updates"),
    ("system-more", "Controllers and power"),
    ("general", "General"),
    ("downloads", "Downloads"),
    ("notifications", "Notifications"),
    ("content", "Content"),
    ("screenshots", "Screenshots"),
    ("big-picture", "Big Picture"),
    ("emulation", "Emulation"),
    ("integrations", "Integrations"),
    ("compatibility", "Compatibility"),
    ("account-privacy", "Account and Privacy"),
];

pub struct SettingsPage {
    this: WeakEntity<BigPicture>,
    mounted: bool,
    tab: String,
    /// `?tab=` of the location.
    search_tab: Option<String>,
    /// The emulation deep link's system (`?tab=emulation&system=`): a disc
    /// system, or "retroarch".
    emulation_link: Option<String>,
    scroll: ScrollHandle,
    /// The handheld layout: the list of sections, a scroll box of its own
    /// (the panel scrolls the page, the list stays).
    list_scroll: ScrollHandle,
    page_fade: Tween,
    /// The panel drawn, the one leaving, and the cross-fade.
    shown: Option<String>,
    leaving: Option<String>,
    panel_opacity: Tween,
    /// The initial focus target waiting for its panel.
    pending_focus: Option<String>,
    general: general::GeneralState,
    pub(super) downloads: downloads::DownloadsState,
    emulation: emulation::EmulationState,
    integrations: integrations::IntegrationsState,
    compatibility: compatibility::CompatibilityState,
    account_privacy: account_privacy::AccountPrivacyState,
    system: system::SystemState,
    /// The focus of the last frame (the handheld list follows it).
    last_focus: Option<String>,
    language: language_modal::LanguageModalState,
    /// Add Directory's `FileExplorerModal`.
    file_picker: crate::big_picture::modals::file_explorer::FileExplorerModal,
}

/// The device's settings, read ahead of the page (`system`).
pub(in crate::big_picture) fn read_system(cx: &mut gpui::App) {
    system::load(cx);
}

impl SettingsPage {
    pub fn new(this: WeakEntity<BigPicture>) -> Self {
        SettingsPage {
            this,
            mounted: false,
            tab: "general".into(),
            search_tab: None,
            emulation_link: None,
            scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            page_fade: Tween::new(0., 240., ease_out),
            shown: None,
            leaving: None,
            panel_opacity: Tween::new(1., 180., ease_out),
            pending_focus: None,
            general: Default::default(),
            downloads: Default::default(),
            emulation: Default::default(),
            integrations: Default::default(),
            compatibility: Default::default(),
            account_privacy: Default::default(),
            system: Default::default(),
            last_focus: None,
            language: Default::default(),
            file_picker: crate::big_picture::modals::file_explorer::FileExplorerModal::new(
                |root| &mut root.pages.settings.file_picker,
                "download-directories-file-picker",
            ),
        }
    }

    /// The location changed: `?tab=` and the page's (un)mount.
    pub fn location_changed(&mut self, settings: bool, search: &str) {
        if !settings {
            crate::services::game_space::stale();
            crate::big_picture::handheld::hints::back_within_page(false);
            screenshots::unmount();
            if self.mounted {
                let this = self.this.clone();
                *self = SettingsPage::new(this);
            }
            return;
        }
        let tab = search
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("tab="))
            .filter(|tab| ALL_TABS.iter().any(|(id, _)| id == tab))
            .map(str::to_string);
        if let Some(tab) = &tab
            && self.mounted
        {
            self.select(tab);
        }
        self.search_tab = tab;
        // the section's effect on the deep link: that detail view
        self.emulation_link = emulation::deep_link_system(search);
        if self.emulation.requested {
            emulation::apply_deep_link(&mut self.emulation, self.emulation_link.clone());
        }
    }

    fn visible_tabs(&self) -> Vec<(&'static str, &'static str)> {
        let signed_in = crate::app::user_details().is_some();
        ALL_TABS
            .iter()
            .copied()
            .filter(|(id, _)| *id != "account-privacy" || signed_in)
            // every debrid service turned off: nothing to show
            .filter(|(id, _)| *id != "integrations" || integrations::first_checkbox().is_some())
            // the System tab belongs to the handheld layout
            .filter(|(id, _)| {
                !id.starts_with("system-") || crate::big_picture::handheld::enabled()
            })
            .collect()
    }

    fn mount(&mut self, cx: &mut Context<BigPicture>) {
        self.mounted = true;
        self.page_fade = Tween::new(0., 240., ease_out);
        self.page_fade.set(1., Instant::now());
        if let Some(tab) = self.search_tab.clone() {
            // (`system` was one tab once)
            self.tab = if tab == "system" {
                "system-connections".into()
            } else {
                tab
            };
        } else if crate::big_picture::handheld::enabled() {
            // the handheld list opens on its first row
            self.tab = ALL_TABS[0].0.into();
        }
        self.pending_focus = self.initial_focus();
        reload_general_with(self.this.clone(), cx);
    }

    /// The selected tab.
    pub fn tab(&self) -> &str {
        &self.tab
    }

    /// Selects a tab.
    fn select(&mut self, tab: &str) -> bool {
        if self.tab == tab {
            return false;
        }
        self.tab = tab.to_string();
        true
    }

    /// The settings page, for `/settings`.
    pub fn render(&mut self, window: &mut Window, cx: &mut Context<BigPicture>) -> AnyElement {
        crate::big_picture::handheld::top_bar::scrolled(
            "/settings",
            -f32::from(self.scroll.offset().y),
        );
        art::begin_frame();
        if !self.mounted {
            self.mount(cx);
        }
        let now = Instant::now();
        let tabs = self.visible_tabs();
        if !tabs.iter().any(|(id, _)| *id == self.tab) {
            self.tab = tabs.first().map_or("general", |t| t.0).to_string();
        }
        let handheld = crate::big_picture::handheld::enabled();
        // the handheld list: the focused row is the section shown
        // (moving along the list; arriving on another row goes to the
        // selected one)
        let focus = nav::current_focus_id();
        if handheld
            && let Some(tab) = focus.as_deref().and_then(|f| f.strip_prefix(NAV_PREFIX))
            && tabs.iter().any(|(id, _)| *id == tab)
        {
            let last = self.last_focus.as_deref();
            let arrived = !last.is_some_and(|f| f.starts_with(NAV_PREFIX));
            if !arrived && last != focus.as_deref() {
                self.select(tab);
            } else if arrived && tab != self.tab && self.pending_focus.is_none() {
                self.pending_focus = Some(nav_id(&self.tab));
            }
        }
        self.last_focus = focus;
        let index = tabs.iter().position(|(id, _)| *id == self.tab).unwrap_or(0);

        // the old panel fades out, then the new one fades in and takes the
        // focus
        // (a handheld's list steps through the panels: they change at once)
        if handheld && self.shown.as_ref().is_some_and(|shown| *shown != self.tab) {
            self.shown = Some(self.tab.clone());
            self.leaving = None;
            self.pending_focus = self.initial_focus();
        }
        match &self.shown {
            None => self.shown = Some(self.tab.clone()),
            Some(shown) if *shown != self.tab && self.leaving.is_none() => {
                self.leaving = self.shown.take();
                self.panel_opacity.set(0., now);
            }
            _ => {}
        }
        if let Some(_leaving) = &self.leaving
            && !self.panel_opacity.running(now)
        {
            self.leaving = None;
            self.shown = Some(self.tab.clone());
            self.panel_opacity = Tween::new(0., 180., ease_out);
            self.panel_opacity.set(1., now);
            self.pending_focus = self.initial_focus();
        }
        if self.page_fade.running(now) || self.panel_opacity.running(now) {
            window.request_animation_frame();
        }
        // a tab's data on its first showing (on mount)
        if self.shown.as_deref() == Some("downloads") {
            if !self.downloads.requested {
                self.downloads.requested = true;
                downloads::refresh(cx);
            }
        } else {
            self.downloads.requested = false;
        }
        if self.shown.as_deref() != Some("screenshots") {
            screenshots::unmount();
        }
        // the Emulation section mounts (its loading) and unmounts (its state
        // goes)
        if self.shown.as_deref() == Some("emulation") {
            if !self.emulation.requested {
                self.emulation.requested = true;
                // the initial view: the deep link's detail
                emulation::apply_deep_link(&mut self.emulation, self.emulation_link.clone());
                emulation::load(cx);
            }
        } else if self.emulation.requested {
            self.emulation = Default::default();
        }
        // Integrations: its token fields live while it is mounted
        if self.shown.as_deref() == Some("integrations") {
            if self.integrations.inputs.is_empty() {
                self.integrations.inputs = (0..4)
                    .map(|_| crate::big_picture::components::input::InputState::new(cx))
                    .collect();
            }
        } else if !self.integrations.inputs.is_empty() {
            self.integrations = Default::default();
        }
        // Compatibility: the common redistributables' check on mount, then every 5s
        if self.shown.as_deref() == Some("compatibility") {
            if !self.compatibility.requested {
                self.compatibility.requested = true;
                compatibility::poll(true, cx);
            }
        } else if self.compatibility.requested {
            self.compatibility = Default::default();
        }
        // Account and Privacy: the blocked users on mount
        if self.shown.as_deref() == Some("account-privacy") {
            if !self.account_privacy.requested {
                self.account_privacy.requested = true;
                account_privacy::load(cx);
            }
        } else if self.account_privacy.requested {
            self.account_privacy = Default::default();
        }
        if handheld {
            system::note_updates(cx);
        }
        // System: the device's readings on mount
        if self.shown.as_deref().is_some_and(|tab| tab.starts_with("system-")) {
            if !self.system.requested {
                self.system = system::opening();
                system::load(cx);
            }
        } else if self.system.requested {
            self.system = Default::default();
        }
        // the new panel's focus, on the next frame
        if self.leaving.is_none()
            && let Some(id) = self.pending_focus.take()
        {
            window.on_next_frame(move |window, _| {
                nav::set_focus(&id, window);
            });
        }

        // LB / RB: the previous / next tab, the scroll cue
        let this = self.this.clone();
        let step = |delta: isize| {
            let this = this.clone();
            let ids: Vec<String> = tabs.iter().map(|t| t.0.to_string()).collect();
            Handler::new(move |_, cx| {
                let ids = ids.clone();
                let _ = this.update(cx, |root, cx| {
                    // the bumpers are the virtual keyboard's while it is open
                    if root.keyboard.is_open() {
                        return;
                    }
                    let page = &mut root.pages.settings;
                    let index = ids.iter().position(|id| *id == page.tab).unwrap_or(0) as isize;
                    let next = index + delta;
                    if next < 0 || next as usize >= ids.len() {
                        return;
                    }
                    if page.select(&ids[next as usize]) {
                        nav::audio::play(nav::audio::Cue::Scroll);
                        cx.notify();
                    }
                });
            })
        };
        let inner_buttons = crate::big_picture::handheld::top_bar::inner_tab_buttons();
        let inner_labels = crate::big_picture::handheld::top_bar::inner_tab_labels();
        // the handheld layout: B on a panel goes back to the list
        if handheld {
            let in_panel = nav::focus_within_region(PANEL_REGION_ID)
                && nav::active_layer_id()
                    .is_none_or(|l| l == hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID);
            crate::big_picture::handheld::hints::back_within_page(in_panel);
            let row = nav_id(&self.tab);
            nav::input::listen(
                "settings-b",
                Listen::Button(nav::input::PadButton::B),
                Handler::new(move |window, _| {
                    let layered = nav::active_layer_id()
                        .is_some_and(|l| l != hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID);
                    let in_panel = nav::focus_within_region(PANEL_REGION_ID);
                    if !layered && in_panel {
                        nav::set_focus(&row, window);
                    }
                }),
            );
        }
        nav::input::listen("settings-lb", Listen::Button(inner_buttons.0), step(-1));
        nav::input::listen("settings-rb", Listen::Button(inner_buttons.1), step(1));
        let _ = index;

        let viewport = window.viewport_size();
        let page_w = f32::from(viewport.width) - crate::big_picture::layout::sidebar::spacer();
        let shown = self.shown.clone().unwrap_or_else(|| self.tab.clone());
        let panel_opacity = self.panel_opacity.value(now);
        let this = self.this.clone();
        let tab_items: Vec<TabsItem> = tabs
            .iter()
            .map(|(id, label)| TabsItem::new(*id, crate::big_picture::components::exact(label)))
            .collect();
        let content_w = self.content_width(window);
        let general = &self.general;
        let downloads = &self.downloads;
        let emulation_state = &self.emulation;
        let integrations_state = &self.integrations;
        let compatibility_state = &self.compatibility;
        let account_privacy_state = &self.account_privacy;
        let system_state = &self.system;
        // an active subscription (the Content tab's souvenirs)
        let subscribed = {
            let session = crate::app::session(cx).read(cx);
            session.signed_in && session.has_subscription
        };
        let nav_this = self.this.clone();
        let tabs_el = if handheld {
            None
        } else {
            Tabs::new(
                "settings-page-tabs",
                tab_items,
                self.tab.clone(),
                move |value, _, cx| {
                    let value = value.to_string();
                    let _ = this.update(cx, |root, cx| {
                        if root.pages.settings.select(&value) {
                            cx.notify();
                        }
                    });
                },
            )
            .variant(TabsVariant::Settings)
            .before_tabs(bumper_badge::bumper_badge(inner_labels.0, false).into_any_element())
            .after_tabs(bumper_badge::bumper_badge(inner_labels.1, false).into_any_element())
            .render(window, cx)
        };
        language_modal::ensure_search(&mut self.language, cx);
        // the download directories' `FileExplorerModal` (in the modal layer)
        if let Some(picker) = self.file_picker.render(window, cx) {
            crate::big_picture::components::modal::layer_portal(picker);
        }
        // the download directories' context menu (Remove), a portal
        if shown == "general"
            && let Some(menu) = general::render_directory_menu(window)
        {
            crate::big_picture::components::modal::layer_portal(menu);
        }
        let app: &App = cx;
        // the language picker modal (General's language section holds it)
        if let Some(modal) = language_modal::render(&self.language, window, app) {
            crate::big_picture::components::modal::layer_portal(modal);
        }
        // the handheld list stays where it is while the page scrolls the
        // panel: it moves down by the page's scroll, within the screen's
        // height (less the bar and the hints)
        let page_y = -f32::from(self.scroll.offset().y);
        let list_scroll = self.list_scroll.clone();
        let list_h = (f32::from(viewport.height)
            - crate::big_picture::handheld::header_pull()
            - theme::spacing(22.)
            + theme::HEADER_HEIGHT
            - crate::big_picture::handheld::hints::HEIGHT
            - theme::spacing(4.))
        .max(200.);
        let content = nav::elements::in_scroll(SCROLL_ID, || {
            Group::vertical(nav_ids::SETTINGS_PAGE_REGION_ID).scope(|| {
                let build_panel = |window: &mut Window| match shown.as_str() {
                    "general" => general::render(general, content_w, window),
                    tab if tab.starts_with("system-") => {
                        system::render(system_state, system::Part::of(tab), content_w, window)
                    }
                    "downloads" => downloads::render(downloads, window),
                    "notifications" => notifications::render(content_w, window),
                    "content" => content::render(subscribed, window),
                    "screenshots" => screenshots::render(content_w, window),
                    "big-picture" => bigpicture::render(content_w, window),
                    "emulation" => emulation::render(emulation_state, content_w, window),
                    "integrations" => integrations::render(integrations_state, window, app),
                    "compatibility" => compatibility::render(compatibility_state, window),
                    "account-privacy" => {
                        account_privacy::render(account_privacy_state, content_w, window)
                    }
                    _ => div().into_any_element(),
                };
                if handheld {
                    // the list of sections, then the panel
                    let selected = self.tab.clone();
                    let list = nav::elements::in_scroll(LIST_SCROLL_ID, || Group::vertical(NAV_REGION_ID).scope(|| {
                        let rows: Vec<AnyElement> = tabs
                            .iter()
                            .enumerate()
                            .map(|(index, (id, label))| {
                                let item_id = nav_id(id);
                                let is_selected = *id == selected;
                                let visible = nav::is_focus_visible(&item_id);
                                let pick = {
                                    let this = nav_this.clone();
                                    let id = id.to_string();
                                    Handler::new(move |_, cx| {
                                        let _ = this.update(cx, |root, cx| {
                                            if root.pages.settings.select(&id) {
                                                cx.notify();
                                            }
                                        });
                                    })
                                };
                                let overrides = hydra_bp_nav::FocusOverrides::new()
                                    .with(
                                        hydra_bp_nav::FocusDirection::Up,
                                        match index.checked_sub(1) {
                                            Some(previous) => {
                                                hydra_bp_nav::FocusOverrideTarget::item(nav_id(
                                                    tabs[previous].0,
                                                ))
                                            }
                                            None => section::header_return(),
                                        },
                                    )
                                    .with(
                                        hydra_bp_nav::FocusDirection::Down,
                                        match tabs.get(index + 1) {
                                            Some(next) => hydra_bp_nav::FocusOverrideTarget::item(
                                                nav_id(next.0),
                                            ),
                                            None => hydra_bp_nav::FocusOverrideTarget::Block,
                                        },
                                    )
                                    .with(
                                        hydra_bp_nav::FocusDirection::Left,
                                        hydra_bp_nav::FocusOverrideTarget::Block,
                                    )
                                    .with(
                                        hydra_bp_nav::FocusDirection::Right,
                                        hydra_bp_nav::FocusOverrideTarget::Region {
                                            region_id: PANEL_REGION_ID.into(),
                                            entry_direction: Some(
                                                hydra_bp_nav::FocusDirection::Down,
                                            ),
                                            initial_focus_id: None,
                                            prefer_remembered_focus: None,
                                        },
                                    );
                                let color = if is_selected {
                                    theme::background()
                                } else {
                                    theme::white(0.78)
                                };
                                let row = nav::elements::FocusItem::new(item_id.clone())
                                    .label(label.to_string())
                                    .primary(pick.clone())
                                    .on_click(pick)
                                    .navigation_overrides(overrides)
                                    .wrap(
                                        div()
                                            .id(gpui::SharedString::from(item_id))
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .gap(px(theme::spacing(4.)))
                                            .w_full()
                                            .h(px(56.))
                                            .px(px(theme::spacing(3.)))
                                            .rounded(px(crate::big_picture::theme::corner(14.)))
                                            .text_size(px(18.))
                                            .line_height(theme::normal_line_height(18.))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(color)
                                            .when(is_selected, |d| d.bg(theme::white(0.96)))
                                            .child(
                                                // the icon in its tile
                                                div()
                                                    .flex()
                                                    .flex_none()
                                                    .items_center()
                                                    .justify_center()
                                                    .size(px(36.))
                                                    .rounded(px(crate::big_picture::theme::corner(10.)))
                                                    .bg(if is_selected {
                                                        theme::background()
                                                    } else {
                                                        theme::white(0.08)
                                                    })
                                                    .child(crate::big_picture::components::icon(
                                                        nav_icon(id),
                                                        20.,
                                                        theme::white(if is_selected {
                                                            1.
                                                        } else {
                                                            0.78
                                                        }),
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(crate::big_picture::components::exact(
                                                        label,
                                                    )),
                                            )
                                            .children(
                                                id.strip_prefix("system-")
                                                    .and_then(|_| {
                                                        system::summary(
                                                            system_state,
                                                            system::Part::of(id),
                                                        )
                                                    })
                                                    .map(|value| {
                                                        div()
                                                            .flex_none()
                                                            .max_w(px(96.))
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .text_ellipsis()
                                                            .text_size(px(14.))
                                                            .font_weight(gpui::FontWeight::NORMAL)
                                                            .text_color(if is_selected {
                                                                theme::shade(0.6)
                                                            } else {
                                                                theme::white(0.5)
                                                            })
                                                            .child(value)
                                                    }),
                                            )
                                            .when(visible, |d| {
                                                d.child(
                                                    div()
                                                        .absolute()
                                                        .top(px(-4.))
                                                        .left(px(-4.))
                                                        .right(px(-4.))
                                                        .bottom(px(-4.))
                                                        .rounded(px(crate::big_picture::theme::corner(18.)))
                                                        .border(px(2.))
                                                        .border_color(theme::white(0.9)),
                                                )
                                            }),
                                    );
                                // Hydra's own settings come under their name
                                if *id == "general" && index > 0 {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .pt(px(14.))
                                                .pb(px(4.))
                                                .px(px(14.))
                                                .text_size(px(13.))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(theme::white(0.45))
                                                .child("HYDRA"),
                                        )
                                        .child(row)
                                        .into_any_element()
                                } else {
                                    row.into_any_element()
                                }
                            })
                            .collect();
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .gap(px(6.))
                            .w(px(NAV_WIDTH))
                            .child(nav::elements::region_probe(NAV_REGION_ID))
                            .child(
                                div()
                                    .pb(px(theme::spacing(4.)))
                                    .text_size(px(30.))
                                    .line_height(px(36.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme::white(1.))
                                    .child(crate::app::tr_or(
                                        "big_picture.handheld_tab_settings",
                                        "Settings",
                                    )),
                            )
                            .children(rows)
                            .into_any_element()
                    }));
                    let list = div()
                        .relative()
                        .flex_none()
                        .w(px(NAV_WIDTH + 8.))
                        .ml(px(-4.))
                        .top(px(page_y))
                        .h(px(list_h))
                        .child(nav::elements::scroll_probe(LIST_SCROLL_ID, &list_scroll))
                        .child(
                            div()
                                .id("settings-list")
                                .size_full()
                                // room for the focus ring
                                .px(px(4.))
                                .pb(px(8.))
                                .overflow_y_scroll()
                                .track_scroll(&list_scroll)
                                .child(list),
                        );
                    let panel_title = tabs
                        .iter()
                        .find(|(id, _)| *id == shown)
                        .map(|(_, label)| crate::big_picture::components::exact(label));
                    let panel = Group::vertical(PANEL_REGION_ID)
                        .navigation_overrides(hydra_bp_nav::FocusOverrides::new().with(
                            hydra_bp_nav::FocusDirection::Left,
                            hydra_bp_nav::FocusOverrideTarget::item(nav_id(&selected)),
                        ))
                        .scope(|| build_panel(window));
                    return div()
                        .relative()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(NAV_GAP))
                        .w(px(page_w))
                        .pt(px(theme::spacing(22.)))
                        .px(px(theme::spacing(16.)))
                        .pb(px(theme::spacing(20.)))
                        .child(nav::elements::region_probe(
                            nav_ids::SETTINGS_PAGE_REGION_ID,
                        ))
                        .child(list)
                        .child(
                            div()
                                .relative()
                                .w(px(content_w + CARD_INSET))
                                .flex_none()
                                .opacity(panel_opacity)
                                .text_color(theme::text_secondary())
                                .line_height(gpui::relative(1.4))
                                .child(nav::elements::region_probe(PANEL_REGION_ID))
                                .children(panel_title.map(|title| {
                                    div()
                                        .pb(px(theme::spacing(6.)))
                                        .text_size(px(26.))
                                        .line_height(px(36.))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(theme::white(1.))
                                        .child(title)
                                }))
                                .child(panel),
                        )
                        .into_any_element();
                }
                let panel = build_panel(window);
                // the stack: as wide as its content, centered
                div()
                    .relative()
                    .flex()
                    .justify_center()
                    .items_start()
                    .w(px(page_w))
                    .pt(px(theme::spacing(24.)))
                    .px(px(theme::spacing(16.)))
                    .pb(px(theme::spacing(12.)))
                    .child(nav::elements::region_probe(
                        nav_ids::SETTINGS_PAGE_REGION_ID,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_stretch()
                            .gap(px(theme::spacing(8.)))
                            .max_w_full()
                            // the tabs row: as wide as its content
                            .child(
                                div()
                                    .relative()
                                    .flex_none()
                                    .child(crate::big_picture::components::fx::probe_exact(
                                        "settings-page-tabs-row",
                                    ))
                                    .children(tabs_el),
                            )
                            .child(
                                // the content: 72px on each side
                                div()
                                    .w(px(content_w + 2. * theme::spacing(18.)))
                                    .px(px(theme::spacing(18.)))
                                    .child(
                                        div()
                                            .w(px(content_w))
                                            .opacity(panel_opacity)
                                            .text_color(theme::text_secondary())
                                            // the copy: line height 1.4
                                            .line_height(gpui::relative(1.4))
                                            .child(panel),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
        });
        art::end_frame(window);
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .top(px(-crate::big_picture::handheld::header_pull()))
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .bg(theme::background())
                    .opacity(self.page_fade.value(now))
                    .child(
                        div()
                            .id("scroll-area-page")
                            .relative()
                            .size_full()
                            .child(nav::elements::scroll_probe(SCROLL_ID, &self.scroll))
                            .child(
                                div()
                                    .id("settings-page")
                                    .size_full()
                                    // the page's own background, in the scrolled layer, so text
                                    // on it is LCD
                                    .bg(theme::background())
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(content),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The content's width: the tab row's (the stack is as wide as its
    /// content), less the content's 72px sides.
    fn content_width(&self, window: &Window) -> f32 {
        if crate::big_picture::handheld::enabled() {
            let page = f32::from(window.viewport_size().width)
                - crate::big_picture::layout::sidebar::spacer()
                - 2. * theme::spacing(16.);
            // less each section card's padding and border
            return (page - NAV_WIDTH - NAV_GAP - CARD_INSET).max(0.);
        }
        let tabs = crate::big_picture::components::fx::bounds("settings-page-tabs-row")
            .map(|b| f32::from(b.size.width));
        let viewport = f32::from(window.viewport_size().width)
            - crate::big_picture::layout::sidebar::spacer()
            - 2. * theme::spacing(16.);
        let row = tabs.unwrap_or(1415.14).min(viewport);
        (row - 2. * theme::spacing(18.)).max(0.)
    }
}

impl SettingsPage {
    /// The initial focus target: none for an emulation deep link (the detail
    /// view focuses its executable button).
    fn initial_focus(&self) -> Option<String> {
        if self.tab == "emulation" && self.emulation_link.is_some() {
            return None;
        }
        // the handheld layout: the section's row in the list
        if crate::big_picture::handheld::enabled() {
            return Some(nav_id(&self.tab));
        }
        initial_focus(&self.tab)
    }
}

/// A tab's initial focus target (an item).
fn initial_focus(tab: &str) -> Option<String> {
    match tab {
        "general" => Some(general::DOWNLOAD_DIRECTORIES_DEFAULT_SELECT_ID.into()),
        "downloads" => Some(downloads::SEED_AFTER_DOWNLOAD_COMPLETE.into()),
        "notifications" => Some(notifications::DOWNLOAD_NOTIFICATIONS.into()),
        "content" => Some(content::AUTOPLAY_GAME_TRAILERS.into()),
        "screenshots" => Some(screenshots::ENABLED.into()),
        "big-picture" => Some(bigpicture::ENABLE_VIRTUAL_KEYBOARD.into()),
        "emulation" => Some(emulation::card_focus_id("ps1")),
        "integrations" => integrations::first_checkbox().map(Into::into),
        "compatibility" => Some(compatibility::COMMON_REDIST_BUTTON_ID.into()),
        "account-privacy" => crate::app::user_details()
            .is_some()
            .then(|| account_privacy::PRIVACY_SELECT_ID.into()),
        _ => None,
    }
}

fn reload_general_with(this: WeakEntity<BigPicture>, _cx: &mut App) {
    crate::ui_thread::spawn("bp-settings-general", general::load, move |state, cx| {
        let _ = this.update(cx, |root, cx| {
            root.pages.settings.general = state;
            cx.notify();
        });
    });
}

/// The General tab's folders again (after a preference change).
pub fn reload_general(cx: &mut App) {
    if let Some(root) = crate::big_picture::root() {
        reload_general_with(root.downgrade(), cx);
    }
}
