//! The home page's hero: the featured game over its animated hero art (the
//! shared animated hero layers and overlay of the library hero), its logo
//! (or title), description and two actions.

use gpui::{
    AnyElement, FontWeight, ImageSource, IntoElement, ObjectFit, ParentElement, Rgba, Styled,
    StyledImage, Window, div, img, prelude::*, px,
};
use hydra_bp_data::helpers::preferred_assets::resolve_preferred_game_assets;
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_core::library::LibraryGame;

use super::data::HomeGame;
use crate::big_picture::components::button::{Button, Size, Variant};
use crate::big_picture::components::exact;
use crate::big_picture::nav::{self, Handler, elements::Group, layout as nav_ids};
use crate::big_picture::pages::library::art::{self, Made};
use crate::big_picture::pages::library::hero::{
    HeroState, background_layers, overlay_gradient, overlay_gradient_bright,
};
use crate::big_picture::theme;

/// The hero's height.
pub const HERO_HEIGHT: f32 = 750.;
/// On a handheld the hero leaves room for the first row under it.
const HANDHELD_HERO_HEIGHT: f32 = 500.;

/// The hero's height for the current layout.
pub fn height() -> f32 {
    if crate::big_picture::handheld::enabled() {
        HANDHELD_HERO_HEIGHT
    } else {
        HERO_HEIGHT
    }
}
/// The logo's width.
const LOGO_W: f32 = 520.;
const LOGO_H: f32 = 260.;

/// Handhelds: the width of the row of the player's numbers.
const CARDS_W: f32 = 1080.;

pub const ADD_TO_LIBRARY_ID: &str = "home-hero-add-to-library";
pub const OPEN_GAME_PAGE_ID: &str = "home-hero-open-game-page";
/// "What do I play?" (the handheld layout).
const PICK_ID: &str = "home-hero-pick";
/// The note on the game.
const NOTE_ID: &str = "home-hero-note";
pub const DOWNLOAD_ID: &str = "home-hero-download";
pub const ACTIONS_REGION_ID: &str = "home-hero-actions";

pub fn is_action(id: &str) -> bool {
    matches!(
        id,
        ADD_TO_LIBRARY_ID | OPEN_GAME_PAGE_ID | DOWNLOAD_ID | PICK_ID | NOTE_ID
    )
}

pub struct HeroProps<'a> {
    pub game: &'a HomeGame,
    /// The featured game's library entry, if any.
    pub library_game: Option<&'a LibraryGame>,
    /// Where down / up lead from the hero.
    pub down: Option<FocusOverrideTarget>,
    pub up: FocusOverrideTarget,
    pub adding: bool,
    pub on_open: Handler,
    /// Launch Game / Download Game
    pub on_download_or_play: Handler,
    pub on_add_to_library: Handler,
}

/// The home hero. Returns the section and the hero's dominant color.
pub fn render(
    state: &mut HeroState,
    props: HeroProps,
    width: f32,
    window: &mut Window,
) -> (AnyElement, Option<Rgba>) {
    let scale = window.scale_factor();
    let (device_w, device_h) = (
        (width * scale).round() as u32,
        (height() * scale).round() as u32,
    );
    // the library game's preferred assets over the featured game's
    let assets =
        resolve_preferred_game_assets(props.library_game.map(|g| &*g.0), Some(&props.game.obj));
    let (layers, dominant) = background_layers(state, &assets.hero_src, device_w, device_h, window);
    let overlay = if crate::big_picture::handheld::enabled() {
        overlay_gradient_bright(device_h)
    } else {
        overlay_gradient(device_h)
    };
    let fill = |image| {
        img(ImageSource::Render(image))
            .absolute()
            .inset_0()
            .size_full()
            .object_fit(ObjectFit::Fill)
    };

    let content = content(&props, &assets.logo_src, dominant, window);
    let section = div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(height()))
        .overflow_hidden()
        .bg(theme::background())
        .text_color(theme::text())
        .children(layers)
        .children(overlay.image().map(fill))
        .child(content)
        .into_any_element();
    (section, dominant)
}

fn content(
    props: &HeroProps,
    logo_src: &str,
    dominant: Option<Rgba>,
    window: &mut Window,
) -> AnyElement {
    let scale = window.scale_factor();
    let game = props.game;
    // the shorter handheld hero takes a shorter logo
    let logo_h = if crate::big_picture::handheld::enabled() {
        110.
    } else {
        LOGO_H
    };
    let logo_w = if crate::big_picture::handheld::enabled() {
        420.
    } else {
        LOGO_W
    };
    let logo = (!logo_src.is_empty()).then(|| {
        let (w, h) = (
            (logo_w * scale).round() as u32,
            (logo_h * scale).round() as u32,
        );
        art::picture(
            &format!("bp-hero-logo:{w}x{h}:{logo_src}"),
            logo_src,
            move |image| Made::from(art::contain_fit(&image, w, h)),
        )
    });
    // the logo, or its fallback once it failed
    let fallback = div()
        .max_w_full()
        .text_size(px(56.))
        .font_weight(FontWeight::BOLD)
        .line_height(px(56.))
        .text_color(theme::primary())
        .child(game.title.clone());
    let logo_box = div()
        .flex()
        .items_start()
        .justify_start()
        .w(px(logo_w))
        .max_w_full()
        .h(px(logo_h))
        .flex_none()
        .map(|d| match &logo {
            None => d.child(fallback),
            Some(art) if art.is_failed() => d.child(fallback),
            Some(art) => match art.ready() {
                // contained, at the left, centred vertically
                Some((image, (w, h))) => d.child(
                    div().flex().items_center().size_full().child(
                        img(ImageSource::Render(image))
                            .flex_none()
                            .w(px(w as f32 / scale))
                            .h(px(h as f32 / scale))
                            .object_fit(ObjectFit::Fill),
                    ),
                ),
                None => d,
            },
        });

    // handhelds: the player's numbers for the game, the game page's cards
    // in their smaller kind
    let cards = props
        .library_game
        .filter(|_| crate::big_picture::handheld::enabled())
        .map(stat_cards)
        .filter(|cards| !cards.is_empty());

    let up = props.up.clone();
    let down = props.down.clone().unwrap_or(FocusOverrideTarget::Block);
    let in_library = props.library_game.is_some();
    let has_executable = props
        .library_game
        .and_then(|g| g.str("executablePath"))
        .is_some_and(|p| !p.is_empty());
    let second_id = if in_library {
        DOWNLOAD_ID
    } else {
        ADD_TO_LIBRARY_ID
    };
    // a handheld opens on the game to resume: Launch Game comes first
    let play_first = in_library && has_executable && crate::big_picture::handheld::enabled();
    let (leading_id, trailing_id) = if play_first {
        (second_id, OPEN_GAME_PAGE_ID)
    } else {
        (OPEN_GAME_PAGE_ID, second_id)
    };
    let trailing_overrides = FocusOverrides::new()
        .with(FocusDirection::Left, nav::get_item_focus_target(leading_id))
        .with(
            FocusDirection::Right,
            if play_first {
                nav::get_item_focus_target(PICK_ID)
            } else {
                FocusOverrideTarget::Block
            },
        )
        .with(FocusDirection::Up, up.clone())
        .with(FocusDirection::Down, down.clone());
    // the handheld layout: something else to play
    let pick_overrides = play_first.then(|| {
        FocusOverrides::new()
            .with(
                FocusDirection::Left,
                nav::get_item_focus_target(trailing_id),
            )
            .with(FocusDirection::Right, FocusOverrideTarget::Block)
            .with(FocusDirection::Up, up.clone())
            .with(FocusDirection::Down, down.clone())
    });
    let leading_overrides = FocusOverrides::new()
        .with(
            FocusDirection::Left,
            nav::get_item_focus_target(nav_ids::sidebar_item_ids::HOME),
        )
        .with(
            FocusDirection::Right,
            nav::get_item_focus_target(trailing_id),
        )
        .with(FocusDirection::Up, up)
        .with(FocusDirection::Down, down);
    let (open_overrides, second_overrides) = if play_first {
        (trailing_overrides, leading_overrides)
    } else {
        (leading_overrides, trailing_overrides)
    };

    let note = play_first
        .then(|| props.library_game.and_then(|g| crate::services::game_notes::of(g.id())))
        .flatten();
    let actions = Group::horizontal(ACTIONS_REGION_ID).scope(|| {
        // the note on the game, last in the row
        let note_button = pick_overrides.as_ref().zip(props.library_game).map(
            |(overrides, game)| {
                let overrides = overrides
                    .clone()
                    .with(FocusDirection::Left, nav::get_item_focus_target(PICK_ID));
                note_button(NOTE_ID, game, overrides).render(window)
            },
        );
        let mut view = Button::new(OPEN_GAME_PAGE_ID, exact("View Details"))
            .size(Size::Large)
            .variant(if play_first {
                Variant::Secondary
            } else {
                Variant::Primary
            })
            .navigation_overrides(open_overrides)
            .on_click(props.on_open.clone());
        if !play_first {
            view.color = dominant;
        }
        view.steal_focus_on_appear = !play_first;
        view.suppress_auto_scroll = true;
        // the handheld layout, beside Continue: three dots (A's hint says
        // what they open)
        let dots = play_first;
        if dots {
            view = view.icon("dots-three-bold", 26.);
            view.label = None;
        }
        let mut second = if in_library {
            // the game is open behind Hydra: back to it
            let running = play_first
                && props.library_game.is_some_and(|game| {
                    crate::services::handheld_play::running().is_some_and(|r| r.id() == game.id())
                });
            let (label, icon) = if running {
                ("Return to Game", "play-fill")
            } else if play_first {
                ("Continue", "play-fill")
            } else if has_executable {
                ("Launch Game", "play-fill")
            } else {
                ("Download Game", "download-simple")
            };
            Button::new(DOWNLOAD_ID, exact(label))
                .size(Size::Large)
                .variant(Variant::Primary)
                .icon(icon, 24.)
                .navigation_overrides(second_overrides)
                .on_click(if running {
                    Handler::new(|_, cx| crate::services::handheld_play::go_back(cx))
                } else {
                    props.on_download_or_play.clone()
                })
        } else {
            Button::new(ADD_TO_LIBRARY_ID, exact("Add to Library"))
                .size(Size::Large)
                .variant(Variant::Secondary)
                .icon("plus-circle", 24.)
                .loading(props.adding)
                .navigation_overrides(second_overrides)
                .on_click(props.on_add_to_library.clone())
        };
        second.suppress_auto_scroll = true;
        if play_first {
            second.color = dominant;
            second.steal_focus_on_appear = true;
        }
        let (leading, trailing) = if play_first {
            (second, view)
        } else {
            (view, second)
        };
        div()
            .relative()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme::spacing(4.)))
            .child(nav::elements::region_probe(ACTIONS_REGION_ID))
            .child(leading.render(window))
            .child(trailing.render(window))
            .children(pick_overrides.map(|overrides| {
                let overrides = overrides.with(
                    FocusDirection::Right,
                    nav::get_item_focus_target(NOTE_ID),
                );
                Button::new(
                    PICK_ID,
                    crate::app::tr_or("big_picture.pick_title", "What do I play?"),
                )
                .size(Size::Large)
                .variant(Variant::Secondary)
                .icon("sparkle", 24.)
                .navigation_overrides(overrides)
                .on_click(Handler::new(|_, cx| {
                    crate::big_picture::handheld::dialogs::pick(cx)
                }))
                .render(window)
            }))
            .children(note_button)
            .children(note.as_ref().map(|note| {
                // (what the buttons leave of the row)
                div().flex().flex_1().min_w_0().child(note_line(note))
            }))
            .map(|d| {
                if dots {
                    crate::big_picture::handheld::hints::verb(
                        OPEN_GAME_PAGE_ID,
                        exact("View Details"),
                    );
                }
                d
            })
            .into_any_element()
    });

    // the hero's content: its own layer (it overlaps the animated hero
    // picture), so only text on an opaque button is LCD there.
    div()
        .compositing_layer()
        .absolute()
        .left_0()
        .right_0()
        .map(|d| {
            // the handheld layout: under the top bar, the picture shows
            // between the buttons and the first row
            if crate::big_picture::handheld::enabled() {
                d.top(px(theme::HEADER_HEIGHT + 48.))
            } else {
                d.bottom_0()
            }
        })
        .flex()
        .flex_row()
        .items_end()
        .justify_between()
        .gap(px(theme::spacing(12.)))
        .px(px(theme::spacing(16.)))
        .pb(px(theme::spacing(16.)))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(if crate::big_picture::handheld::enabled() {
                    22.
                } else {
                    theme::spacing(10.)
                }))
                .max_w(px(if crate::big_picture::handheld::enabled() {
                    CARDS_W
                } else {
                    560.
                }))
                .min_w_0()
                .child(logo_box)
                .when_some(
                    game.description.clone().filter(|d| !d.is_empty()),
                    |d, description| {
                        d.child(
                            div()
                                .max_w(px(520.))
                                .text_color(theme::text())
                                .text_size(px(16.))
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(px(16. * 1.35))
                                .child(description),
                        )
                    },
                )
                .child(actions)
                .when_some(cards, |d, cards| {
                    d.child(
                        div()
                            .mt(px(6.))
                            .flex()
                            .gap(px(theme::spacing(3.)))
                            .w(px(CARDS_W))
                            .children(cards),
                    )
                }),
        )
        .into_any_element()
}

/// The button that writes the note on a game.
pub(in crate::big_picture) fn note_button(
    id: &str,
    game: &LibraryGame,
    overrides: FocusOverrides,
) -> Button {
    let (key, title) = (game.id().to_string(), game.title().to_string());
    crate::big_picture::handheld::hints::verb(
        id,
        crate::app::tr_or("big_picture.note_menu", "Note"),
    );
    let mut button = Button::new(id.to_string(), "")
        .size(Size::Large)
        .variant(Variant::Secondary)
        .icon("pencil-simple", 24.)
        .navigation_overrides(overrides)
        .on_click(Handler::new(move |_, cx| {
            crate::big_picture::handheld::dialogs::note(&key, &title, cx)
        }));
    button.label = None;
    button.suppress_auto_scroll = true;
    button
}

/// The note, where the game is resumed.
pub(in crate::big_picture) fn note_line(note: &crate::services::game_notes::Note) -> AnyElement {
    use crate::big_picture::components::icon;
    let age = crate::big_picture::handheld::dialogs::ago_label(
        crate::services::game_notes::age_days(note),
    );
    div()
        .flex()
        .items_center()
        .gap(px(theme::spacing(3.)))
        .flex_initial()
        .min_w_0()
        .max_w(px(620.))
        .px(px(16.))
        .py(px(10.))
        .rounded(px(theme::corner(14.)))
        .bg(theme::shade(0.72))
        .border_1()
        .border_color(theme::white(0.12))
        .child(icon("pencil-simple", 20., crate::big_picture::handheld::accent()).flex_none())
        .child(
            div()
                .min_w_0()
                .text_size(px(15.))
                .line_height(px(19.))
                .line_clamp(2)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::white(0.95))
                .child(note.text.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .line_height(px(17.))
                .text_color(theme::white(0.55))
                .child(age),
        )
        .into_any_element()
}

/// How long an unanswered question about a game's length waits before it is
/// asked again (a handheld that has just woken up has no network yet).
const STORY_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

/// What is known of a game's length.
#[derive(Clone, Copy)]
enum Story {
    Asked,
    /// The answer (`None`: the service does not know).
    Known(Option<f64>),
    Failed(std::time::Instant),
}

thread_local! {
    /// HowLongToBeat's main story hours by game id, asked once a game.
    static STORY_HOURS: std::cell::RefCell<std::collections::HashMap<String, Story>> =
        std::cell::RefCell::new(Default::default());
}

/// Changes with every answer about a game's length.
static STORY_VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn story_version() -> u64 {
    STORY_VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

/// The usual length of the game's story, asked in the background the first
/// time (the hero redraws when the answer comes).
pub(crate) fn story_hours(id: &str) -> Option<f64> {
    match STORY_HOURS.with(|hours| hours.borrow().get(id).copied()) {
        Some(Story::Known(hours)) => return hours,
        Some(Story::Asked) => return None,
        Some(Story::Failed(at)) if at.elapsed() < STORY_RETRY => return None,
        _ => {}
    }
    let (shop, object_id) = id.split_once(':')?;
    let path = format!("/games/{shop}/{object_id}/how-long-to-beat");
    let id = id.to_string();
    STORY_HOURS.with(|hours| hours.borrow_mut().insert(id.clone(), Story::Asked));
    let api = crate::app::core().api.clone();
    crate::ui_thread::spawn(
        "home-hero-hltb",
        move || {
            let story = match api.get(&path, &[], hydra_core::api::Options::public()) {
                Ok(list) => Story::Known(
                    list.as_array()
                        .and_then(|list| list.first()?.get("duration")?.as_str())
                        .and_then(crate::game::data::hltb_hours),
                ),
                Err(_) => Story::Failed(std::time::Instant::now()),
            };
            (id, story)
        },
        |(id, story), cx| {
            STORY_HOURS.with(|known| known.borrow_mut().insert(id, story));
            STORY_VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if let Some(root) = crate::big_picture::root() {
                root.update(cx, |_, cx| cx.notify());
            }
        },
    );
    None
}

/// The player's numbers for a game of their library: their time, the
/// story's usual length, their achievements, the cloud save.
fn stat_cards(game: &LibraryGame) -> Vec<AnyElement> {
    use crate::big_picture::pages::game::hero::{line, stat_card_sized, story_label};
    let mut cards = Vec::new();
    let played_ms = game.displayed_play_time();
    let played_hours = played_ms / 3_600_000.;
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
            let period =
                format_relative_date(Some(DateInput::Text(date)), Some(&language), None, now_ms);
            line("game_card_last_session", "Last session: {{n}}", &period)
        })
        .unwrap_or_else(|| line("game_card_never_played", "Not played yet", ""));
    cards.push(stat_card_sized(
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
        true,
    ));
    if let Some(story) = story_hours(game.id()) {
        let left = (story - played_hours).ceil();
        cards.push(stat_card_sized(
            "flag",
            "HowLongToBeat".into(),
            story_label(story),
            line("game_card_story", "the story", ""),
            Some((played_hours / story) as f32),
            if left > 0. {
                line("game_card_left", "About {{n}} h left", &format!("{left:.0}"))
            } else {
                line("game_card_past", "You are past the usual time", "")
            },
            false,
            true,
        ));
    }
    if let Some(total) = game.number("achievementCount").filter(|t| *t > 0.) {
        let unlocked = game.number("unlockedAchievementCount").unwrap_or(0.);
        let left = (total - unlocked).max(0.);
        cards.push(stat_card_sized(
            "trophy",
            crate::app::tr_or("big_picture.game_card_achievements", "Achievements").to_string(),
            format!("{unlocked:.0}"),
            line("game_card_of", "of {{n}}", &format!("{total:.0}")),
            Some((unlocked / total) as f32),
            if left > 0. {
                line("hero_achievements_left", "{{n}} to go", &format!("{left:.0}"))
            } else {
                line("hero_achievements_all", "All of them", "")
            },
            false,
            true,
        ));
    }
    // off the charger: how long the battery lasts with this game
    if let Some(battery) = crate::services::system_status::get()
        .battery
        .filter(|battery| !battery.plugged)
        && let Some(minutes) = crate::services::battery_use::of(game.id())
            .and_then(|used| used.minutes_for(battery.percent))
    {
        cards.push(stat_card_sized(
            "battery-high",
            line("battery_title", "Battery", ""),
            crate::services::battery_use::time_label(minutes),
            String::new(),
            None,
            line("battery_with_game", "with this game", ""),
            false,
            true,
        ));
    }
    // the cloud save, once its state is this game's (the home page asks
    // for it as it draws the hero)
    if crate::cloud_save::page::shows_game(game.shop(), game.object_id())
        && let Some((_, state)) = crate::big_picture::pages::game::cloud_label(game)
    {
        cards.push(stat_card_sized(
            "cloud",
            line("game_card_cloud", "Cloud save", ""),
            state.to_string(),
            String::new(),
            None,
            String::new(),
            true,
            true,
        ));
    }
    cards
}
