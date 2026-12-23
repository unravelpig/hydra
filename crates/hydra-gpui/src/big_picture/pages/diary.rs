//! The play diary (`/diary`, the handheld layout): the month as a calendar,
//! each day with the cover of what was played most and how long; beside it
//! the month in numbers, or the day's games.

use std::rc::Rc;

use chrono::{Datelike, Local, NaiveDate};
use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, Styled,
    StyledImage, Window, div, img, prelude::*, px,
};
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_core::library::LibraryGame;

use super::library::art;
use crate::big_picture::components::button::{Button, Size, Variant};
use crate::big_picture::components::vertical_game_card::cover_art_at;
use crate::big_picture::components::{icon, outline};
use crate::big_picture::handheld;
use crate::big_picture::nav::{self, Handler, elements::FocusItem, elements::Group};
use crate::big_picture::theme;
use crate::services::play_diary::{self, Month, Played};

const PAGE_REGION_ID: &str = nav::layout::DIARY_PAGE_REGION_ID;
const GRID_REGION_ID: &str = "diary-grid";
const PANEL_REGION_ID: &str = "diary-panel";
const PREVIOUS_ID: &str = "diary-previous";
const NEXT_ID: &str = "diary-next";
const GAP: f32 = 8.;
const PANEL_W: f32 = 372.;
/// The games listed beside the calendar.
const LISTED: usize = 5;

fn tr(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.{key}"), default)
}

type By = (Rc<Vec<LibraryGame>>, u64, i32, u32);

#[derive(Default)]
pub struct DiaryPage {
    /// The month shown, from this one: 0, -1...
    back: i32,
    /// The day whose games are listed (`None`: the month's).
    day: Option<u32>,
    /// The month read last, and what it was read from.
    month: Option<(By, Rc<Month>)>,
}

/// The first day of the month `back` months from `today`'s.
fn first_day(today: NaiveDate, back: i32) -> NaiveDate {
    let months = today.year() * 12 + today.month0() as i32 + back;
    NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1)
        .unwrap_or(today)
}

fn days_in(first: NaiveDate) -> u32 {
    let next = first_day(first, 1);
    (next - first).num_days() as u32
}

/// "3 h 05 min", "40 min".
fn time_label(minutes: f64) -> String {
    let minutes = minutes.round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

/// "3:05", for a day's corner.
fn short_label(minutes: f64) -> String {
    let minutes = minutes.round() as u64;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{}:{:02} h", minutes / 60, minutes % 60)
    }
}

fn day_id(day: u32) -> String {
    format!("diary-day-{day}")
}

fn change(f: impl Fn(&mut DiaryPage) + 'static) -> Handler {
    Handler::new(move |_, cx| {
        if let Some(root) = crate::big_picture::root() {
            root.update(cx, |root, cx| {
                f(&mut root.pages.diary);
                cx.notify();
            });
        }
    })
}

impl DiaryPage {
    fn read(&mut self, first: NaiveDate) -> Rc<Month> {
        let library = crate::big_picture::library::games();
        let by = (library, play_diary::version(), first.year(), first.month());
        if let Some((known, month)) = &self.month
            && Rc::ptr_eq(&known.0, &by.0)
            && (known.1, known.2, known.3) == (by.1, by.2, by.3)
        {
            return month.clone();
        }
        let month = Rc::new(play_diary::month(&by.0, by.2, by.3));
        self.month = Some((by, month.clone()));
        month
    }

    pub fn render(&mut self, window: &mut Window) -> AnyElement {
        art::begin_frame();
        let language = crate::app::i18n().language().to_string();
        let today = Local::now().date_naive();
        let first = first_day(today, self.back);
        let count = days_in(first);
        let month = self.read(first);
        let viewport = window.viewport_size();
        let side = theme::spacing(16.);
        let page_w =
            f32::from(viewport.width) - crate::big_picture::layout::sidebar::spacer() - 2. * side;
        let calendar_w = (page_w - PANEL_W - theme::spacing(8.)).max(420.);
        let page_h = f32::from(viewport.height) - handheld::header_pull() - handheld::hints::HEIGHT;
        // the focus on a day lists it
        if let Some(day) = nav::current_focus_id()
            .as_deref()
            .and_then(|id| id.strip_prefix("diary-day-"))
            .and_then(|day| day.parse().ok())
            && nav::input_mode() == hydra_bp_nav::input_mode::InputMode::Gamepad
        {
            self.day = Some(day);
        }
        // and on the month's arrows, the month
        if nav::is_focus_visible(PREVIOUS_ID) || nav::is_focus_visible(NEXT_ID) {
            self.day = None;
        }
        let day = self.day.filter(|day| *day <= count);
        // down from the arrows: today, or the last day played
        let down = if self.back == 0 {
            today.day()
        } else {
            month.days.keys().next_back().copied().unwrap_or(1)
        };

        let content = Group::vertical(PAGE_REGION_ID).scope(|| {
            div()
                .relative()
                .flex()
                .gap(px(theme::spacing(8.)))
                .size_full()
                .px(px(side))
                .pt(px(theme::spacing(4.)))
                .child(nav::elements::region_probe(PAGE_REGION_ID))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(px(calendar_w))
                        .child(self.header(first, down, &language, window))
                        .child(calendar(
                            first, today, &month, day, &language, calendar_w, page_h, window,
                        )),
                )
                .child(self.panel(first, &month, day, &language, window))
                .into_any_element()
        });
        art::end_frame(window);
        content
    }

    fn header(&self, first: NaiveDate, down: u32, language: &str, window: &mut Window) -> AnyElement {
        let step = |id: &'static str, icon_name: &'static str, by: i32, off: bool| {
            let mut button = Button::new(id, "")
                .variant(Variant::Secondary)
                .size(Size::Icon)
                .icon(icon_name, 22.)
                .disabled(off)
                .navigation_overrides(FocusOverrides::new().with(
                    FocusDirection::Down,
                    FocusOverrideTarget::item(day_id(down)),
                ))
                .on_click(change(move |page| {
                    page.back = (page.back + by).min(0);
                    page.day = None;
                }));
            button.label = None;
            button
        };
        let previous = step(PREVIOUS_ID, "caret-left", -1, false).render(window);
        let next = step(NEXT_ID, "caret-right", 1, self.back >= 0).render(window);
        let name = hydra_i18n::intl::capitalize(&hydra_i18n::intl::month_long(
            language,
            first.month() as usize,
        ));
        div()
            .flex()
            .items_center()
            .gap(px(theme::spacing(3.)))
            .child(
                div()
                    .flex_1()
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::white(1.))
                    .child(format!("{name} {}", first.year())),
            )
            .child(previous)
            .child(next)
            .into_any_element()
    }

    /// The month in numbers, or the day's games.
    fn panel(
        &self,
        first: NaiveDate,
        month: &Month,
        day: Option<u32>,
        language: &str,
        window: &mut Window,
    ) -> AnyElement {
        let games: Vec<Played> = match day {
            Some(day) => month.days.get(&day).cloned().unwrap_or_default(),
            None => month.games(),
        };
        let minutes: f64 = games.iter().filter_map(|g| g.minutes).sum();
        let title: SharedString = match day.and_then(|day| first.with_day(day)) {
            Some(date) => hydra_i18n::intl::capitalize(&format!(
                "{} {}",
                hydra_i18n::intl::weekday_long(language, date.weekday().num_days_from_monday() as usize),
                date.day()
            ))
            .into(),
            None => tr("diary_month", "This month"),
        };
        let days = month.days.len();
        let line: Option<String> = if day.is_none() {
            (days > 0).then(|| {
                let mut line = if days == 1 {
                    tr("diary_day", "1 day played").to_string()
                } else {
                    tr("diary_days", "{{n}} days played").replace("{{n}}", &days.to_string())
                };
                if month.streak() > 1 {
                    line.push_str(" \u{b7} ");
                    line.push_str(
                        &tr("diary_streak", "{{n}} in a row")
                            .replace("{{n}}", &month.streak().to_string()),
                    );
                }
                line
            })
        } else {
            games.is_empty().then(|| tr("diary_rest", "Nothing played").to_string())
        };
        let most = games
            .iter()
            .filter_map(|g| g.minutes)
            .fold(0f64, f64::max)
            .max(1.);
        let rows = Group::vertical(PANEL_REGION_ID).scope(|| {
            let rows: Vec<AnyElement> = games
                .iter()
                .take(LISTED)
                .enumerate()
                .map(|(index, game)| game_row(index, game, most, window))
                .collect();
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(nav::elements::region_probe(PANEL_REGION_ID))
                .children(rows)
                .into_any_element()
        });
        let empty = month.days.is_empty().then(|| {
            div()
                .text_size(px(16.))
                .line_height(px(23.))
                .text_color(theme::white(0.6))
                .child(tr(
                    "diary_empty",
                    "It fills as you play: how long, what, and the achievements of each day",
                ))
        });
        let achievements = if day.is_none() { month.achievements() } else { 0 };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(theme::spacing(4.)))
            .w(px(PANEL_W))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(17.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(handheld::accent())
                            .child(title),
                    )
                    .when(minutes >= 1., |d| {
                        d.child(
                            div()
                                .text_size(px(36.))
                                .line_height(px(44.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::white(1.))
                                .child(time_label(minutes)),
                        )
                    })
                    .children(line.map(|line| {
                        div()
                            .text_size(px(16.))
                            .line_height(px(21.))
                            .text_color(theme::white(0.65))
                            .child(line)
                    }))
                    .when(achievements > 0, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .pt(px(2.))
                                .text_size(px(16.))
                                .line_height(px(21.))
                                .text_color(theme::white(0.65))
                                .child(icon("trophy", 18., theme::white(0.65)))
                                .child(
                                    tr("diary_achievements", "{{n}} achievements")
                                        .replace("{{n}}", &achievements.to_string()),
                                ),
                        )
                    }),
            )
            .child(rows)
            .children(empty)
            .into_any_element()
    }
}

/// A game of the list: its cover, its time and a bar of it.
fn game_row(index: usize, game: &Played, most: f64, window: &mut Window) -> AnyElement {
    let id = format!("diary-game-{index}");
    let open = {
        let (key, title) = (game.key.clone(), game.title.clone());
        Handler::new(move |_, cx| {
            if let Some((shop, object_id)) = key.split_once(':') {
                let path =
                    hydra_bp_data::helpers::game::game_details_path(shop, object_id, Some(&title));
                cx.defer(move |cx| {
                    crate::big_picture::navigate(&path, cx);
                });
            }
        })
    };
    handheld::hints::opens(&id);
    let picture = game
        .cover
        .as_deref()
        .and_then(|url| cover_art_at(url, 46., 62., window, None).image());
    let mut line = match game.minutes {
        Some(minutes) => time_label(minutes),
        None => tr("diary_played", "Played").to_string(),
    };
    if game.achievements > 0 {
        line.push_str(" \u{b7} ");
        line.push_str(
            &tr("diary_achievements", "{{n}} achievements")
                .replace("{{n}}", &game.achievements.to_string()),
        );
    }
    let part = (game.minutes.unwrap_or(0.) / most) as f32;
    let visible = nav::is_focus_visible(&id);
    FocusItem::new(id.clone())
        .label(game.title.clone())
        .primary(open.clone())
        .on_click(open)
        .wrap(
            div()
                .id(SharedString::from(id))
                .relative()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(10.))
                .rounded(px(theme::corner(14.)))
                .bg(theme::white(0.045))
                .border_1()
                .border_color(theme::white(0.07))
                .child(
                    div()
                        .flex_none()
                        .w(px(46.))
                        .h(px(62.))
                        .rounded(px(theme::corner(6.)))
                        .bg(theme::white(0.08))
                        .children(picture.map(|image| {
                            img(gpui::ImageSource::Render(image))
                                .size_full()
                                .rounded(px(theme::corner(6.)))
                                .object_fit(gpui::ObjectFit::Cover)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(16.))
                                .line_height(px(21.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::white(1.))
                                .child(game.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .line_height(px(18.))
                                .text_color(theme::white(0.62))
                                .child(line),
                        )
                        .when(part > 0., |d| {
                            d.child(
                                div()
                                    .mt(px(3.))
                                    .h(px(4.))
                                    .w(gpui::relative(part.clamp(0.03, 1.)))
                                    .rounded(px(theme::corner(2.)))
                                    .bg(handheld::accent()),
                            )
                        }),
                )
                .when(visible, |d| {
                    d.child(outline(3., 2., 14., theme::white(1.)))
                }),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn calendar(
    first: NaiveDate,
    today: NaiveDate,
    month: &Month,
    chosen: Option<u32>,
    language: &str,
    width: f32,
    page_h: f32,
    window: &mut Window,
) -> AnyElement {
    let count = days_in(first);
    let lead = first.weekday().num_days_from_monday();
    let weeks = (lead + count).div_ceil(7);
    let cell_w = (width - 6. * GAP) / 7.;
    // the header, the weekdays and the room under it
    let cell_h = ((page_h - 122. - GAP * (weeks as f32 - 1.)) / weeks as f32).clamp(56., 124.);
    let most = month
        .days
        .values()
        .map(|games| games.iter().filter_map(|g| g.minutes).sum::<f64>())
        .fold(0f64, f64::max)
        .max(60.);
    let names = div().flex().gap(px(GAP)).pt(px(10.)).pb(px(6.)).children((0..7).map(|day| {
        div()
            .w(px(cell_w))
            .flex()
            .justify_center()
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::white(0.5))
            .child(hydra_i18n::intl::weekday_short(language, day))
    }));
    let grid = Group::grid(GRID_REGION_ID).scope(|| {
        let cells: Vec<AnyElement> = (0..weeks * 7)
            .map(|index| {
                let day = (index + 1).checked_sub(lead).filter(|d| (1..=count).contains(d));
                let Some(day) = day else {
                    return div().w(px(cell_w)).h(px(cell_h)).into_any_element();
                };
                let to = |other: Option<u32>| other.filter(|d| (1..=count).contains(d));
                let mut overrides = FocusOverrides::new()
                    .with(
                        FocusDirection::Up,
                        match to(day.checked_sub(7)) {
                            Some(up) => FocusOverrideTarget::item(day_id(up)),
                            None => FocusOverrideTarget::item(PREVIOUS_ID),
                        },
                    )
                    .with(
                        FocusDirection::Down,
                        match to(Some(day + 7)) {
                            Some(down) => FocusOverrideTarget::item(day_id(down)),
                            None => FocusOverrideTarget::Block,
                        },
                    );
                let column = index % 7;
                overrides.set(
                    FocusDirection::Left,
                    Some(match to(Some(day - 1)).filter(|_| column > 0) {
                        Some(left) => FocusOverrideTarget::item(day_id(left)),
                        None => FocusOverrideTarget::Block,
                    }),
                );
                // the week's end: on to the games beside it
                let right = to(Some(day + 1)).filter(|_| column < 6);
                overrides.set(
                    FocusDirection::Right,
                    Some(match right {
                        Some(right) => FocusOverrideTarget::item(day_id(right)),
                        None if month.days.contains_key(&day) => {
                            FocusOverrideTarget::item("diary-game-0")
                        }
                        None => FocusOverrideTarget::Block,
                    }),
                );
                day_cell(
                    day,
                    month.days.get(&day),
                    first.with_day(day) == Some(today),
                    chosen == Some(day),
                    most,
                    (cell_w, cell_h),
                    overrides,
                    window,
                )
            })
            .collect();
        div()
            .relative()
            .flex()
            .flex_wrap()
            .gap(px(GAP))
            .w(px(width + 0.5))
            .child(nav::elements::region_probe(GRID_REGION_ID))
            .children(cells)
            .into_any_element()
    });
    div()
        .flex()
        .flex_col()
        .child(names)
        .child(grid)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn day_cell(
    day: u32,
    games: Option<&Vec<Played>>,
    today: bool,
    chosen: bool,
    most: f64,
    (w, h): (f32, f32),
    overrides: FocusOverrides,
    window: &mut Window,
) -> AnyElement {
    let id = day_id(day);
    let minutes: f64 = games.into_iter().flatten().filter_map(|g| g.minutes).sum();
    let achievements: usize = games.into_iter().flatten().map(|g| g.achievements).sum();
    let picture = games
        .and_then(|games| games.first())
        .and_then(|game| game.cover.as_deref())
        .and_then(|url| cover_art_at(url, w, h, window, None).image());
    let played = games.is_some();
    // a press on the day chosen goes back to the month
    let press = change(move |page| {
        page.day = if page.day == Some(day)
            && nav::input_mode() != hydra_bp_nav::input_mode::InputMode::Gamepad
        {
            None
        } else {
            Some(day)
        };
    });
    let visible = nav::is_focus_visible(&id);
    let part = (minutes / most) as f32;
    FocusItem::new(id.clone())
        .label(day.to_string())
        .primary(press.clone())
        .on_click(press)
        .navigation_overrides(overrides)
        .wrap(
            div()
                .id(SharedString::from(id))
                .relative()
                .w(px(w))
                .h(px(h))
                .rounded(px(theme::corner(12.)))
                .bg(theme::white(if played { 0.1 } else { 0.035 }))
                .border_1()
                .border_color(if chosen || today {
                    handheld::accent()
                } else {
                    theme::white(0.06)
                })
                .children(picture.map(|image| {
                    img(gpui::ImageSource::Render(image))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(theme::corner(11.)))
                        .object_fit(gpui::ObjectFit::Cover)
                }))
                // the picture darkens towards its words
                .when(played, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(theme::corner(11.)))
                            .bg(gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(theme::shade(0.45), 0.),
                                gpui::linear_color_stop(theme::shade(0.88), 1.),
                            )),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left(px(10.))
                        .top(px(6.))
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if today {
                            handheld::accent()
                        } else {
                            theme::white(if played { 1. } else { 0.4 })
                        })
                        .child(day.to_string()),
                )
                .when(achievements > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(8.))
                            .top(px(8.))
                            .child(icon("trophy", 16., handheld::accent())),
                    )
                })
                .when(minutes >= 1., |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .bottom(px(11.))
                            .text_size(px(13.))
                            .line_height(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::white(0.95))
                            .child(short_label(minutes)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .bottom(px(6.))
                            .h(px(3.))
                            .w(px(((w - 20.) * part).max(4.)))
                            .rounded(px(theme::corner(2.)))
                            .bg(handheld::accent()),
                    )
                })
                .when(visible, |d| {
                    d.child(outline(3., 1., 12., theme::white(1.)))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_go_back_over_the_years() {
        let today = NaiveDate::from_ymd_opt(2027, 1, 31).unwrap();
        let of = |back| first_day(today, back).format("%Y-%m-%d").to_string();
        assert_eq!(of(0), "2027-01-01");
        assert_eq!(of(-1), "2026-12-01");
        assert_eq!(of(-14), "2025-11-01");
        assert_eq!(days_in(first_day(today, -1)), 31);
        assert_eq!(days_in(NaiveDate::from_ymd_opt(2028, 2, 1).unwrap()), 29);
        assert_eq!(time_label(185.), "3 h 05 min");
        assert_eq!(short_label(59.6), "1:00 h");
    }
}
