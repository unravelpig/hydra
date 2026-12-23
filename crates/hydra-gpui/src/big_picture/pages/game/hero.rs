//! The game page's hero: the game's hero art (the library hero's layers
//! and animated hero image), its logo or title, the short description and
//! the actions.

use gpui::{
    AnyElement, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement, Rgba, Styled,
    StyledImage, Window, div, img, prelude::*, px,
};
use hydra_bp_data::Obj;
use hydra_bp_data::helpers::preferred_assets::resolve_preferred_game_assets;
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_core::library::LibraryGame;

use super::super::library::art::{self, Made, Premul};
use super::super::library::hero::{
    HeroState, background_layers, overlay_gradient, vertical_divider,
};
use super::ids;
use crate::big_picture::components::button::{Button, Size, Variant};
use crate::big_picture::components::exact;
use crate::big_picture::nav::{self, Handler, elements::Group, layout as nav_ids};
use crate::big_picture::theme;

/// The hero's height.
pub const HERO_HEIGHT: f32 = 620.;

/// The hero's height: the whole first screen in the handheld layout.
pub fn height(window: &Window) -> f32 {
    if crate::big_picture::handheld::enabled() {
        f32::from(window.viewport_size().height).max(HERO_HEIGHT)
    } else {
        HERO_HEIGHT
    }
}

/// "Close Game", beside "Return to Game" (the handheld layout).
const CLOSE_GAME_ID: &str = "game-hero-close-game";
/// The note on the game.
const NOTE_ID: &str = "game-hero-note";


pub struct HeroProps<'a> {
    pub shop_details: &'a Obj,
    /// The game as the hero presents it.
    pub game: Option<&'a LibraryGame>,
    /// The operational copy.
    pub operational: Option<&'a LibraryGame>,
    pub download_game: Option<&'a LibraryGame>,
    pub is_game_running: bool,
    pub can_add_to_library: bool,
    /// Where down leads (a block when nothing does).
    pub down: FocusOverrideTarget,
    pub sidebar_entry: FocusOverrideTarget,
    /// The cloud save button's icon and label, when it shows.
    pub cloud: Option<(&'static str, gpui::SharedString)>,
    /// HowLongToBeat's times and the achievements (the handheld layout's
    /// cards along the bottom of the hero).
    pub hltb: Option<&'a [crate::game::data::Hltb]>,
    pub achievements: Option<&'a [hydra_core::achievements::Achievement]>,
    /// The game's achievements page, when it has achievements.
    pub achievements_path: Option<String>,
    /// Opens the download modal.
    pub on_download: Handler,
    /// Opens the game settings modal.
    pub on_open_settings: Handler,
    /// Toggles the favorite (a write through the main app's `set_favorite`).
    pub on_toggle_favorite: Handler,
    /// Adds the game to the library (a write through the main app's
    /// `add_to_library`).
    pub on_add_to_library: Handler,
    /// The finished download's steps: extract, install, select the
    /// executable.
    pub on_extract: Handler,
    pub on_install: Handler,
    pub on_select_executable: Handler,
}

pub fn render(state: &mut HeroState, props: HeroProps, window: &mut Window) -> AnyElement {
    let scale = window.scale_factor();
    // the hero spans the page (the window less the sidebar)
    let width = (f32::from(window.viewport_size().width)
        - crate::big_picture::layout::sidebar::spacer())
    .max(1.);
    let hero_h = height(window);
    let (device_w, device_h) = (
        (width * scale).round() as u32,
        (hero_h * scale).round() as u32,
    );
    let assets_obj = props
        .shop_details
        .get("assets")
        .and_then(serde_json::Value::as_object);
    let assets = resolve_preferred_game_assets(props.game.map(|g| &*g.0), assets_obj);
    let (layers, dominant) = background_layers(state, &assets.hero_src, device_w, device_h, window);

    // background: a 180deg gradient, #101010 to #0a0a0a
    // (over the player's tone in the handheld layout)
    let (r, g, b) = theme::background_rgb();
    let key = format!("bp-game-hero-shell:{device_h}:{r}:{g}:{b}");
    let shell_bg = art::art(&key, move |_| {
        Some(Made::from(art::linear_gradient_image(
            1,
            device_h,
            180.,
            &[
                (Premul::rgba(r + 8, g + 8, b + 8, 1.), 0.),
                (Premul::rgba(r + 2, g + 2, b + 2, 1.), 1.),
            ],
            &[None],
        )))
    });
    let overlay = overlay_gradient(device_h);
    let fill = |image| {
        img(ImageSource::Render(image))
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(ObjectFit::Fill)
    };

    let content = overlay_content(
        &props,
        &assets.logo_src,
        &assets.assets.title,
        dominant,
        window,
    );
    div()
        .id("game-hero")
        .relative()
        .flex_none()
        .w_full()
        .h(px(hero_h))
        .overflow_hidden()
        .children(shell_bg.image().map(fill))
        .child(nav::elements::region_probe(ids::HERO_ACTIONS_REGION_ID))
        .children(layers)
        .children(overlay.image().map(fill))
        .child(content)
        .into_any_element()
}

/// The hero's overlay.
fn overlay_content(
    props: &HeroProps,
    logo_src: &str,
    title: &str,
    dominant: Option<Rgba>,
    window: &mut Window,
) -> AnyElement {
    let scale = window.scale_factor();
    // the logo: 337px wide, at most 50%, its height following
    let logo = (!logo_src.is_empty()).then(|| {
        let w = (337. * scale).round() as u32;
        art::picture(
            &format!("bp-game-logo:{w}:{logo_src}"),
            logo_src,
            // the overlay is a composited layer over the animated hero:
            // its logo is sampled from the full-size upload
            move |image| Made::from(art::contain_fit_trilinear(&image, w, w * 20)),
        )
    });
    let head = match &logo {
        Some(logo) => logo
            .ready()
            .map(|(image, (w, h))| {
                img(ImageSource::Render(image))
                    .flex_none()
                    .w(px(w as f32 / scale))
                    .h(px(h as f32 / scale))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element()
            })
            // the image is there, empty, until the picture arrives
            .unwrap_or_else(|| div().w(px(337.)).into_any_element()),
        // the title
        None => div()
            .max_w(gpui::relative(0.5))
            .text_size(px(48.))
            .font_weight(FontWeight::BOLD)
            .line_height(px(52.8))
            .text_color(gpui::rgb(0xfafafa))
            .child(title.to_string())
            .into_any_element(),
    };
    let description = props
        .shop_details
        .get("short_description")
        .and_then(serde_json::Value::as_str)
        .map(hydra_bp_data::helpers::strings::inline_html_text)
        .unwrap_or_default();

    if crate::big_picture::handheld::enabled() {
        return handheld_content(props, head, description, dominant, window);
    }
    // the overlay content is its own layer (over the animated hero
    // picture): its text is grayscale but on the opaque primary button
    div()
        .compositing_layer()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_start()
        .justify_end()
        .gap(px(theme::spacing(6.)))
        .pt(px(theme::HEADER_HEIGHT + theme::spacing(12.)))
        .pr(px(theme::spacing(24.)))
        .pb(px(theme::spacing(12.)))
        .pl(px(theme::spacing(16.)))
        .child(head)
        .child(
            div()
                .max_w(px(512.))
                .text_size(px(14.))
                .line_height(theme::normal_line_height(14.))
                .text_color(theme::white(0.8))
                .child(description),
        )
        .child(actions(props, dominant, window))
        .into_any_element()
}

/// The handheld layout's overlay: the logo, what the game is, the actions,
/// and the player's own numbers along the bottom.
fn handheld_content(
    props: &HeroProps,
    head: AnyElement,
    description: String,
    dominant: Option<Rgba>,
    window: &mut Window,
) -> AnyElement {
    let details = props.shop_details;
    let first = |key: &str| {
        details
            .get(key)
            .and_then(serde_json::Value::as_array)
            .and_then(|list| list.first())
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("description").and_then(serde_json::Value::as_str))
            })
            .map(str::to_string)
    };
    // the release year: the last four digits of the date
    let year = details
        .get("release_date")
        .and_then(|d| d.get("date"))
        .and_then(serde_json::Value::as_str)
        .and_then(|date| {
            let digits: Vec<&str> = date
                .split(|c: char| !c.is_ascii_digit())
                .filter(|part| part.len() == 4)
                .collect();
            digits.last().map(|year| year.to_string())
        });
    let facts: Vec<String> = [first("genres"), first("developers"), year]
        .into_iter()
        .flatten()
        .filter(|fact| !fact.is_empty())
        .collect();
    let cards = stat_cards(props);
    div()
        .compositing_layer()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_start()
        .justify_between()
        .pt(px(theme::HEADER_HEIGHT + theme::spacing(14.)))
        .px(px(theme::spacing(16.)))
        .pb(px(crate::big_picture::handheld::hints::HEIGHT + theme::spacing(6.)))
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(theme::spacing(5.)))
                .child(head)
                .when(!facts.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(17.))
                            .line_height(theme::normal_line_height(17.))
                            .text_color(theme::white(0.72))
                            .child(facts.join("  ·  ")),
                    )
                })
                .when(!description.is_empty(), |d| {
                    d.child(
                        div()
                            .max_w(px(620.))
                            .max_h(px(78.))
                            .overflow_hidden()
                            .text_size(px(18.))
                            .line_height(px(26.))
                            .text_color(theme::white(0.86))
                            .child(description),
                    )
                })
                .child(div().pt(px(theme::spacing(2.))).children(
                    props
                        .operational
                        .and_then(|game| crate::services::game_notes::of(game.id()))
                        .map(|note| {
                            div()
                                .mb(px(theme::spacing(4.)))
                                .child(super::super::home::note_line(&note))
                        }),
                )
                .child(actions(props, dominant, window))),
        )
        .when(!cards.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .gap(px(theme::spacing(4.)))
                    .w_full()
                    .children(cards),
            )
        })
        .into_any_element()
}

/// A translated line with `{{n}}` replaced.
pub(in crate::big_picture) fn line(key: &str, default: &str, value: &str) -> String {
    crate::app::tr_or(&format!("big_picture.{key}"), default).replace("{{n}}", value)
}

/// A HowLongToBeat time on its card: "27½ h".
pub(in crate::big_picture) fn story_label(hours: f64) -> String {
    let half = if hours.fract() >= 0.5 { "½" } else { "" };
    match hours.floor() {
        0. => format!("{half} h"),
        whole => format!("{whole:.0}{half} h"),
    }
}

/// One card of the hero's bottom row.
fn stat_card(
    icon_name: &'static str,
    label: String,
    value: String,
    unit: String,
    progress: Option<f32>,
    note: String,
    accent: bool,
) -> AnyElement {
    stat_card_sized(icon_name, label, value, unit, progress, note, accent, false)
}

/// [`stat_card`], or its smaller kind (`compact`: the home page's hero).
#[allow(clippy::too_many_arguments)]
pub(in crate::big_picture) fn stat_card_sized(
    icon_name: &'static str,
    label: String,
    value: String,
    unit: String,
    progress: Option<f32>,
    note: String,
    accent: bool,
    compact: bool,
) -> AnyElement {
    use crate::big_picture::components::icon;
    let k = if compact { 0.72 } else { 1. };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(theme::spacing(2.5) * k))
        .p(px(20. * k))
        .rounded(px(crate::big_picture::theme::corner(18. * k)))
        .bg(crate::theme::rgba8(16, 17, 20, 0.86))
        .border_1()
        .border_color(theme::white(0.08))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::spacing(2.)))
                .text_size(px(if compact { 13. } else { 15. }))
                .line_height(theme::normal_line_height(if compact { 13. } else { 15. }))
                .text_color(theme::white(0.7))
                .child(icon(icon_name, 18. * k, theme::white(0.7)))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(theme::spacing(2.)))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(
                            if value.chars().count() > 12 { 22. } else { 30. } * k,
                        ))
                        .line_height(px(34. * k))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if accent {
                            crate::big_picture::handheld::accent()
                        } else {
                            theme::white(1.)
                        })
                        .child(value),
                )
                .when(!unit.is_empty(), |d| {
                    d.child(
                        div()
                            .pb(px(3. * k))
                            .text_size(px(if compact { 13. } else { 16. }))
                            .line_height(theme::normal_line_height(if compact { 13. } else { 16. }))
                            .text_color(theme::white(0.7))
                            .child(unit),
                    )
                }),
        )
        .when_some(progress, |d, progress| {
            d.child(
                div()
                    .relative()
                    .w_full()
                    .h(px(if compact { 3. } else { 4. }))
                    .rounded(crate::big_picture::theme::pill())
                    .bg(theme::white(0.14))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(gpui::relative(progress.clamp(0., 1.)))
                            .rounded(crate::big_picture::theme::pill())
                            .bg(crate::big_picture::handheld::accent()),
                    ),
            )
        })
        .when(!note.is_empty(), |d| {
            d.child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(if compact { 12. } else { 14. }))
                    .line_height(theme::normal_line_height(if compact { 12. } else { 14. }))
                    .text_color(theme::white(0.62))
                    .child(note),
            )
        })
        .into_any_element()
}

/// The player's numbers for this game: their time, HowLongToBeat's, their
/// achievements, their cloud save.
fn stat_cards(props: &HeroProps) -> Vec<AnyElement> {
    let game = props.game.or(props.operational);
    let played_ms = game.map(|g| g.displayed_play_time()).unwrap_or(0.);
    let played_hours = played_ms / 3_600_000.;
    let mut cards = Vec::new();
    if let Some(game) = game {
        let hours = played_hours.floor();
        let minutes = ((played_ms / 60_000.) % 60.).floor();
        let last = game
            .str("lastTimePlayed")
            .map(|date| {
                use hydra_bp_data::helpers::date::{DateInput, format_relative_date};
                let now_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as f64)
                    .unwrap_or(0.);
                let language = crate::app::i18n().language().to_string();
                let period = format_relative_date(
                    Some(DateInput::Text(date)),
                    Some(&language),
                    None,
                    now_ms,
                );
                line("game_card_last_session", "Last session: {{n}}", &period)
            })
            .unwrap_or_else(|| line("game_card_never_played", "Not played yet", ""));
        cards.push(stat_card(
            "clock",
            line("game_card_your_time", "Your time", ""),
            format!("{hours:.0} h"),
            if hours < 100. {
                format!("{minutes:.0} min")
            } else {
                String::new()
            },
            None,
            last,
            false,
        ));
    }
    // the main story's time, and what is left of it
    if let Some(story) = props.hltb.and_then(|list| list.first())
        && let Some(hours) = story.hours
    {
        let left = (hours - played_hours).ceil();
        let note = if game.is_none() {
            String::new()
        } else if left > 0. {
            line("game_card_left", "About {{n}} h left", &format!("{left:.0}"))
        } else {
            line("game_card_past", "You are past the usual time", "")
        };
        cards.push(stat_card(
            "flag",
            "HowLongToBeat".into(),
            story_label(hours),
            line("game_card_story", "the story", ""),
            game.map(|_| (played_hours / hours) as f32),
            note,
            false,
        ));
    }
    if let Some(list) = props.achievements.filter(|list| !list.is_empty()) {
        let unlocked = list.iter().filter(|a| a.unlocked).count();
        let latest = list
            .iter()
            .filter(|a| a.unlocked)
            .max_by_key(|a| a.unlock_time.unwrap_or(0))
            .map(|a| {
                line(
                    "game_card_latest",
                    "Latest: {{n}}",
                    &format!("«{}»", a.display_name),
                )
            })
            .unwrap_or_else(|| line("game_card_none_yet", "None yet", ""));
        cards.push(stat_card(
            "trophy",
            crate::app::tr_or("big_picture.game_card_achievements", "Achievements").to_string(),
            unlocked.to_string(),
            line("game_card_of", "of {{n}}", &list.len().to_string()),
            Some(unlocked as f32 / list.len() as f32),
            latest,
            false,
        ));
    }
    if let Some((_, state)) = &props.cloud {
        cards.push(stat_card(
            "cloud",
            line("game_card_cloud", "Cloud save", ""),
            state.to_string(),
            String::new(),
            None,
            String::new(),
            true,
        ));
    }
    cards
}

/// The label, icon, action and disabled state for a library game that
/// isn't playable yet, from the finished download's step (the main
/// window's `game::finished_step`).
fn library_game_action(
    props: &HeroProps,
) -> (gpui::SharedString, &'static str, Option<Handler>, bool) {
    use crate::app::tr;
    use crate::game::finished_step::{Step, step};
    match props.download_game.and_then(step) {
        Some(Step::Checking) => (tr("downloads.checking_files"), "hourglass", None, true),
        Some(Step::Extracting) => (tr("game_details.extracting"), "archive", None, true),
        Some(Step::Extract) => (
            tr("downloads.extract"),
            "archive",
            Some(props.on_extract.clone()),
            false,
        ),
        Some(Step::Installing) => (tr("downloads.installing"), "hourglass", None, true),
        Some(Step::Install) => (
            tr("game_details.install"),
            "download-simple",
            Some(props.on_install.clone()),
            false,
        ),
        Some(Step::SelectExecutable) => (
            tr("downloads.select_executable"),
            "file",
            Some(props.on_select_executable.clone()),
            false,
        ),
        None => (
            exact("Download Game"),
            "download-simple",
            Some(props.on_download.clone()),
            is_downloading(props.download_game),
        ),
    }
}

/// The game is downloading: active, or extracting.
fn is_downloading(game: Option<&LibraryGame>) -> bool {
    game.is_some_and(hydra_core::library::is_downloading)
}

/// The hero's actions.
fn actions(props: &HeroProps, dominant: Option<Rgba>, window: &mut Window) -> AnyElement {
    let game = props.operational;
    let is_playable_classics = game.is_some_and(|g| {
        g.shop() == "launchbox"
            && g.0
                .get("discs")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|d| !d.is_empty())
    });
    let has_primary = props.is_game_running
        || game.and_then(|g| g.str("executablePath")).is_some()
        || is_playable_classics
        || game.is_some()
        || props.can_add_to_library;
    let catalog_actions = game.is_none() && props.can_add_to_library;
    let show_favorite = game.is_some();
    let show_cloud = props.cloud.is_some();
    let last_right = props.sidebar_entry.clone();
    let down = props.down.clone();
    let item = FocusOverrideTarget::item;
    let home = nav::get_item_focus_target(nav_ids::sidebar_item_ids::HOME);

    let handheld = crate::big_picture::handheld::enabled();
    let overrides = |left: FocusOverrideTarget, right: FocusOverrideTarget| {
        // the handheld row has its own buttons: the row's own order leads
        if handheld {
            return FocusOverrides::new().with(FocusDirection::Down, down.clone());
        }
        FocusOverrides::new()
            .with(FocusDirection::Left, left)
            .with(FocusDirection::Right, right)
            .with(FocusDirection::Down, down.clone())
    };
    let primary_right = if catalog_actions {
        item(ids::HERO_DOWNLOAD_OPTIONS_ID)
    } else if show_favorite {
        item(ids::HERO_OPEN_SETTINGS_ID)
    } else {
        last_right.clone()
    };
    let primary_overrides = overrides(home.clone(), primary_right);
    let settings_left = if catalog_actions {
        item(ids::HERO_DOWNLOAD_OPTIONS_ID)
    } else if has_primary {
        item(ids::HERO_PRIMARY_ACTION_ID)
    } else {
        home.clone()
    };
    let settings_right = if show_cloud {
        item(ids::HERO_OPEN_CLOUD_SAVE_ID)
    } else if show_favorite {
        item(ids::HERO_TOGGLE_FAVORITE_ID)
    } else {
        last_right.clone()
    };
    let settings_overrides = overrides(settings_left, settings_right);

    let options_button = |show: bool| {
        show.then(|| {
            // the handheld layout: X opens the options from anywhere on
            // the hero
            if handheld {
                let open = props.on_open_settings.clone();
                nav::input::listen(
                    "game-hero-x",
                    nav::input::Listen::Button(nav::input::PadButton::X),
                    Handler::new(move |window, cx| {
                        // (not under a modal or the keyboard, nor over the
                        // focused item's own X)
                        let own = nav::current_focus_id()
                            .is_some_and(|id| nav::item_actions_meta(&id).has_press_x);
                        if !own
                            && nav::active_layer_id().as_deref()
                                == Some(nav_ids::BIG_PICTURE_APP_LAYER_ID)
                        {
                            (open.0)(window, cx);
                        }
                    }),
                );
                crate::big_picture::handheld::hints::page_x(crate::app::tr_or(
                    "big_picture.hint_options",
                    "Options",
                ));
            }
            Button::new(
                ids::HERO_OPEN_SETTINGS_ID,
                crate::app::tr("game_details.options"),
            )
            .variant(Variant::Secondary)
            .icon("gear", 24.)
            .on_click(props.on_open_settings.clone())
            .navigation_overrides(settings_overrides.clone())
        })
    };

    let play_handler = {
        let game = game.cloned();
        Handler::new(move |_, cx| {
            let Some(game) = &game else { return };
            if game.shop() == "launchbox" {
                super::play_classics(game, cx);
            } else {
                crate::services::games::play(game.shop(), game.object_id(), cx);
            }
        })
    };

    let (primary, download_options, settings) = if props.is_game_running {
        let close = {
            let game = game.cloned();
            Handler::new(move |_, _| {
                if let Some(game) = &game {
                    crate::services::games::close(game.shop(), game.object_id());
                }
            })
        };
        let close_button = |id: &str| {
            Button::new(id.to_string(), exact("Close Game"))
                .icon("x-circle", 24.)
                .on_click(close.clone())
                .navigation_overrides(primary_overrides.clone())
        };
        if handheld {
            // back to it first; closing it comes next
            (
                Some(
                    Button::new(ids::HERO_PRIMARY_ACTION_ID, exact("Return to Game"))
                        .icon("play-fill", 24.)
                        .on_click(Handler::new(|_, cx| {
                            crate::services::handheld_play::go_back(cx)
                        }))
                        .navigation_overrides(primary_overrides.clone()),
                ),
                Some(close_button(CLOSE_GAME_ID).variant(Variant::Secondary)),
                options_button(show_favorite),
            )
        } else {
            (
                Some(close_button(ids::HERO_PRIMARY_ACTION_ID)),
                None,
                options_button(show_favorite),
            )
        }
    } else if game.and_then(|g| g.str("executablePath")).is_some() || is_playable_classics {
        let label = if handheld {
            crate::app::tr_or("big_picture.handheld_play", "Play")
        } else {
            exact("Launch Game")
        };
        let mut launch = Button::new(ids::HERO_PRIMARY_ACTION_ID, label)
            .icon("play-fill", 24.)
            .on_click(play_handler)
            .navigation_overrides(primary_overrides.clone());
        launch.icon_right = !handheld;
        launch.color = dominant;
        (Some(launch), None, options_button(show_favorite))
    } else if game.is_some() {
        let (label, icon, action, disabled) = library_game_action(props);
        let mut download = Button::new(ids::HERO_PRIMARY_ACTION_ID, label)
            .icon(icon, 24.)
            .disabled(disabled)
            .navigation_overrides(primary_overrides.clone());
        if let Some(action) = action {
            download = download.on_click(action);
        }
        download.color = dominant;
        (Some(download), None, options_button(true))
    } else if !props.can_add_to_library {
        (None, None, None)
    } else {
        let mut add = Button::new(ids::HERO_PRIMARY_ACTION_ID, exact("Add to Library"))
            .icon("plus-circle", 24.)
            .on_click(props.on_add_to_library.clone())
            .navigation_overrides(primary_overrides.clone());
        add.color = dominant;
        let options = Button::new(ids::HERO_DOWNLOAD_OPTIONS_ID, exact("Download Game"))
            .variant(Variant::Secondary)
            .icon("download-simple", 24.)
            .on_click(props.on_download.clone())
            .navigation_overrides(overrides(
                item(ids::HERO_PRIMARY_ACTION_ID),
                if show_favorite {
                    item(ids::HERO_OPEN_SETTINGS_ID)
                } else {
                    last_right.clone()
                },
            ));
        (Some(add), Some(options), None)
    };

    let cloud = props.cloud.clone().map(|(icon, label)| {
        Button::new(ids::HERO_OPEN_CLOUD_SAVE_ID, label)
            .variant(Variant::Secondary)
            .icon(icon, 24.)
            // the cloud save modal (or the sign-in / subscription
            // toast)
            .on_click(Handler::new(|_, cx| {
                if let Some(root) = crate::big_picture::root() {
                    root.update(cx, |root, cx| {
                        root.pages.game.cloud_modal.open(cx);
                        cx.notify();
                    });
                }
            }))
            .navigation_overrides(overrides(
                item(ids::HERO_OPEN_SETTINGS_ID),
                if show_favorite {
                    item(ids::HERO_TOGGLE_FAVORITE_ID)
                } else {
                    last_right.clone()
                },
            ))
    });

    let favorite = show_favorite.then(|| {
        let is_favorite = props.game.or(game).is_some_and(|g| g.flag("favorite"));
        let favorite_left = if show_cloud {
            item(ids::HERO_OPEN_CLOUD_SAVE_ID)
        } else if show_favorite {
            item(ids::HERO_OPEN_SETTINGS_ID)
        } else if catalog_actions && has_primary {
            item(ids::HERO_DOWNLOAD_OPTIONS_ID)
        } else if has_primary {
            item(ids::HERO_PRIMARY_ACTION_ID)
        } else {
            home.clone()
        };
        let mut heart = Button::new(ids::HERO_TOGGLE_FAVORITE_ID, "")
            .variant(Variant::Secondary)
            .size(Size::Icon)
            .icon(if is_favorite { "heart-fill" } else { "heart" }, 24.)
            .on_click(props.on_toggle_favorite.clone())
            .navigation_overrides(overrides(favorite_left, last_right.clone()));
        heart.label = None;
        heart
    });

    let has_divider = primary.is_some() && settings.is_some() && !handheld;
    // the handheld row: tall buttons, the achievements a press away, the
    // cloud save as an icon (its state is on its card below)
    let big = |button: Button| {
        if handheld {
            button.size(Size::Large)
        } else {
            button
        }
    };
    let (primary, download_options, settings) =
        (primary.map(big), download_options.map(big), settings.map(big));
    let cloud = cloud.map(|mut button| {
        if handheld {
            button.label = None;
        }
        big(button)
    });
    let favorite = favorite.map(big);
    let achievements = props
        .achievements_path
        .clone()
        .filter(|_| handheld)
        .map(|path| {
            Button::new(
                "game-hero-achievements",
                crate::app::tr_or("big_picture.game_card_achievements", "Achievements"),
            )
            .variant(Variant::Secondary)
            .size(Size::Large)
            .icon("trophy", 24.)
            .on_click(Handler::new(move |_, cx| {
                crate::big_picture::navigate(&path, cx);
            }))
            .navigation_overrides(
                FocusOverrides::new().with(FocusDirection::Down, down.clone()),
            )
        });
    // the handheld row: each button names its neighbours, in the row's
    // order (the spatial search lost its way between the icon buttons)
    let (mut primary, mut download_options, mut achievements, mut settings, mut cloud, mut favorite) =
        (primary, download_options, achievements, settings, cloud, favorite);
    let mut note = game.filter(|_| handheld).map(|game| {
        super::super::home::note_button(NOTE_ID, game, FocusOverrides::new())
    });
    if handheld {
        let mut row: Vec<&mut Button> = [
            primary.as_mut(),
            download_options.as_mut(),
            achievements.as_mut(),
            settings.as_mut(),
            note.as_mut(),
            cloud.as_mut(),
            favorite.as_mut(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let ids: Vec<String> = row.iter().map(|b| b.focus_id.clone()).collect();
        for (i, button) in row.iter_mut().enumerate() {
            let mut overrides = FocusOverrides::new().with(FocusDirection::Down, down.clone());
            if i > 0 {
                overrides = overrides.with(FocusDirection::Left, item(&ids[i - 1]));
            }
            if let Some(next) = ids.get(i + 1) {
                overrides = overrides.with(FocusDirection::Right, item(next));
            }
            button.navigation_overrides = Some(overrides);
        }
    }
    Group::horizontal(ids::HERO_ACTIONS_REGION_ID).scope(|| {
        div()
            .relative()
            .flex()
            .items_center()
            .gap(px(16.))
            .children(primary.map(|b| b.render(window)))
            .children(download_options.map(|b| b.render(window)))
            .children(achievements.map(|b| div().grayscale_text().child(b.render(window))))
            .when(has_divider, |d| d.child(vertical_divider()))
            // the translucent buttons' labels are grayscale (no opaque box under
            // them in their layer), the primary's LCD
            .children(settings.map(|b| div().grayscale_text().child(b.render(window))))
            .children(note.map(|b| b.render(window)))
            .children(cloud.map(|b| div().grayscale_text().child(b.render(window))))
            .children(favorite.map(|b| div().grayscale_text().child(b.render(window))))
            .into_any_element()
    })
}
