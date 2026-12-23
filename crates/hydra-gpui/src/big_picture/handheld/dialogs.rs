//! The handheld layout's own dialogs, over any page: "What do I play?",
//! removing a game from the storage page, and a download that does not fit.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px};

use crate::big_picture::components::button::{Button, Variant};
use crate::big_picture::components::modal::{Modal, ModalMotion, ModalStyle};
use crate::big_picture::modals::confirmation::{self, ConfirmationModal};
use crate::big_picture::nav::{self, Handler, elements::Group};
use crate::big_picture::theme;
use crate::services::game_space::{self, Entry, Removal};
use crate::services::what_to_play::{self, Reason};

const PICK_LAYER: &str = "handheld-pick-layer";
const PICK_REGION: &str = "handheld-pick-region";
const PICK_TIMES: &str = "handheld-pick-times";
const PICK_MORE: &str = "handheld-pick-more";
const ASK_LAYER: &str = "handheld-ask-layer";
/// The times to choose from, in hours.
const TIMES: [(f64, &str, &str); 4] = [
    (0.5, "half", "Half an hour"),
    (1., "one", "1 hour"),
    (2., "two", "2 hours"),
    (4., "evening", "All evening"),
];
const SHOWN: usize = 3;

enum Kind {
    Pick { time: usize, skip: usize },
    Remove { entry: Entry },
    NoRoom { size: u64, free: u64, go_on: Rc<dyn Fn(&mut App)> },
}

struct Dialog {
    kind: Kind,
    motion: ModalMotion,
    restore: Option<String>,
    busy: bool,
}

thread_local! {
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
}

fn tr(key: &str, default: &str) -> SharedString {
    crate::app::tr_or(&format!("big_picture.{key}"), default)
}

fn redraw(cx: &mut App) {
    if let Some(root) = crate::big_picture::root() {
        // (a dialog may be opened from inside the root's own update)
        cx.defer(move |cx| root.update(cx, |_, cx| cx.notify()));
    }
}

fn open(kind: Kind, cx: &mut App) {
    let mut motion = ModalMotion::new();
    motion.set_visible(true, Instant::now());
    DIALOG.with(|dialog| {
        *dialog.borrow_mut() = Some(Dialog {
            kind,
            motion,
            restore: nav::current_focus_id(),
            busy: false,
        })
    });
    redraw(cx);
}

fn close(restore: bool, window: &mut Window, cx: &mut App) {
    let dialog = DIALOG.with(|dialog| {
        let mut slot = dialog.borrow_mut();
        if slot.as_ref().is_some_and(|dialog| dialog.busy) {
            return None;
        }
        slot.take()
    });
    if let Some(id) = dialog.and_then(|dialog| dialog.restore)
        && restore
    {
        nav::request_focus_when_available(&id, window);
    }
    redraw(cx);
}

fn closer() -> Handler {
    Handler::new(|window, cx| close(true, window, cx))
}

pub fn pick(cx: &mut App) {
    open(Kind::Pick { time: 1, skip: 0 }, cx);
}

pub fn remove(entry: Entry, cx: &mut App) {
    open(Kind::Remove { entry }, cx);
}

/// `go_on` downloads it all the same.
pub fn no_room(size: u64, free: u64, go_on: impl Fn(&mut App) + 'static, cx: &mut App) {
    let go_on = Rc::new(go_on);
    open(Kind::NoRoom { size, free, go_on }, cx);
}

/// "148 GB".
pub fn size_label(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.;
    match gb {
        gb if gb >= 100. => format!("{gb:.0} GB"),
        gb if gb >= 1. => format!("{gb:.1} GB"),
        gb => format!("{:.0} MB", gb * 1024.),
    }
}

fn hours_label(hours: f64) -> String {
    if hours < 1. {
        format!("{:.0} min", (hours * 60.).max(5.))
    } else {
        format!("{hours:.0} h")
    }
}

/// "3 months": how long ago, in the player's words.
pub fn ago_label(days: i64) -> String {
    let of = |one: (&str, &str), many: (&str, &str), n: i64| {
        if n == 1 {
            tr(one.0, one.1).to_string()
        } else {
            tr(many.0, many.1).replace("{{n}}", &n.to_string())
        }
    };
    match days {
        ..=0 => tr("ago_today", "today").to_string(),
        1 => tr("ago_yesterday", "yesterday").to_string(),
        2..=59 => tr("ago_days", "{{n}} days ago").replace("{{n}}", &days.to_string()),
        60..=729 => of(
            ("ago_month", "a month ago"),
            ("ago_months", "{{n}} months ago"),
            days / 30,
        ),
        _ => of(
            ("ago_year", "a year ago"),
            ("ago_years", "{{n}} years ago"),
            days / 365,
        ),
    }
}

fn reason_label(reason: Reason) -> String {
    match reason {
        Reason::Finish(left) => tr("pick_finish", "About {{n}} to the end: it fits today")
            .replace("{{n}}", &hours_label(left)),
        Reason::GoOn(days, left) => {
            let last = tr("pick_last", "You last played it {{when}}")
                .replace("{{when}}", &ago_label(days));
            match left {
                Some(left) => format!(
                    "{last} \u{b7} {}",
                    tr("pick_left", "about {{n}} left").replace("{{n}}", &hours_label(left))
                ),
                None => last,
            }
        }
        Reason::Short(story) => tr("pick_short", "A short one to begin: about {{n}}")
            .replace("{{n}}", &hours_label(story)),
        Reason::Start(Some(story)) => {
            tr("pick_start", "Not begun yet \u{b7} the story takes about {{n}}")
                .replace("{{n}}", &hours_label(story))
        }
        Reason::Start(None) => tr("pick_new", "Not begun yet").to_string(),
    }
}

/// The open dialog, into the modal layer.
pub fn render(window: &mut Window) {
    enum Shown {
        Pick(usize, usize),
        Remove(Entry, bool),
        NoRoom(u64, u64, Rc<dyn Fn(&mut App)>),
    }
    let shown = DIALOG.with(|dialog| {
        dialog.borrow().as_ref().map(|dialog| match &dialog.kind {
            Kind::Pick { time, skip } => Shown::Pick(*time, *skip),
            Kind::Remove { entry } => Shown::Remove(entry.clone(), dialog.busy),
            Kind::NoRoom { size, free, go_on } => Shown::NoRoom(*size, *free, go_on.clone()),
        })
    });
    let Some(shown) = shown else { return };
    // (the handlers take the dialog themselves: it is out while it draws)
    let Some(motion) = DIALOG.with(|dialog| {
        dialog
            .borrow_mut()
            .as_mut()
            .map(|dialog| std::mem::take(&mut dialog.motion))
    }) else {
        return;
    };
    let element = match shown {
        Shown::Pick(time, skip) => render_pick(time, skip, &motion, window),
        Shown::Remove(entry, busy) => render_remove(entry, busy, &motion, window),
        Shown::NoRoom(size, free, go_on) => render_no_room(size, free, go_on, &motion, window),
    };
    DIALOG.with(|dialog| {
        if let Some(dialog) = dialog.borrow_mut().as_mut() {
            dialog.motion = motion;
        }
    });
    if let Some(element) = element {
        crate::big_picture::components::modal::layer_portal(element);
    }
}

fn render_pick(
    time: usize,
    skip: usize,
    motion: &ModalMotion,
    window: &mut Window,
) -> Option<AnyElement> {
    let library = crate::big_picture::library::games();
    let candidates =
        what_to_play::candidates(&library, crate::big_picture::pages::home::story_hours);
    let ranked = what_to_play::rank(&candidates, TIMES[time].0);
    let pages = ranked.len().div_ceil(SHOWN).max(1);
    let shown: Vec<_> = ranked
        .into_iter()
        .skip(skip % pages * SHOWN)
        .take(SHOWN)
        .collect();
    let viewport_w = f32::from(window.viewport_size().width);
    Modal {
        layer_id: PICK_LAYER.into(),
        title: tr("pick_title", "What do I play?"),
        description: Some(tr("pick_description", "How long do you have?")),
        initial_focus_id: Some(format!("{PICK_TIMES}-{}", TIMES[time].1)),
        on_close: closer(),
        close_on_backdrop: true,
        close_on_b: true,
        busy: false,
        style: ModalStyle {
            width: 760f32.min(viewport_w - 32.),
            ..ModalStyle::default()
        },
        cover_image: None,
    }
    .render(motion, window, move |window| {
        Group::vertical(PICK_REGION).scope(|| {
            let times = Group::horizontal(PICK_TIMES).scope(|| {
                div()
                    .relative()
                    .flex()
                    .gap(px(theme::spacing(3.)))
                    .child(nav::elements::region_probe(PICK_TIMES))
                    .children(
                        TIMES
                            .iter()
                            .enumerate()
                            .map(|(index, (_, id, label))| {
                                Button::new(
                                    format!("{PICK_TIMES}-{id}"),
                                    tr(&format!("pick_time_{id}"), label),
                                )
                                .variant(if index == time {
                                    Variant::Primary
                                } else {
                                    Variant::Secondary
                                })
                                .on_click(Handler::new(move |_, cx| {
                                    DIALOG.with(|dialog| {
                                        if let Some(dialog) = dialog.borrow_mut().as_mut() {
                                            dialog.kind = Kind::Pick {
                                                time: index,
                                                skip: 0,
                                            };
                                        }
                                    });
                                    redraw(cx);
                                }))
                                .render(window)
                            })
                            .collect::<Vec<_>>(),
                    )
            });
            let empty = shown.is_empty();
            let games: Vec<AnyElement> = shown
                .into_iter()
                .enumerate()
                .filter_map(|(index, (key, reason))| {
                    let game = library.iter().find(|game| game.id() == key)?;
                    let installed = hydra_bp_data::library_page::is_playable(game);
                    let path = hydra_bp_data::helpers::game::game_details_path(
                        game.shop(),
                        game.object_id(),
                        Some(game.title()),
                    );
                    let mut why = reason_label(reason);
                    if !installed {
                        why = format!("{why} \u{b7} {}", tr("pick_not_here", "not installed"));
                    }
                    Some(super::link_row(
                        &format!("handheld-pick-game-{index}"),
                        if installed { "play-fill" } else { "download-simple" },
                        game.title().to_string().into(),
                        why.into(),
                        Handler::new(move |window, cx| {
                            close(false, window, cx);
                            let path = path.clone();
                            cx.defer(move |cx| {
                    crate::big_picture::navigate(&path, cx);
                });
                        }),
                        None,
                    ))
                })
                .collect();
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(theme::spacing(4.)))
                .w_full()
                .child(nav::elements::region_probe(PICK_REGION))
                .child(times)
                .children(games)
                .children(empty.then(|| {
                    div()
                        .py(px(theme::spacing(6.)))
                        .text_size(px(16.))
                        .text_color(theme::text_secondary())
                        .child(tr(
                            "pick_empty",
                            "There is nothing to suggest yet: install a game and it shows here",
                        ))
                }))
                .children((pages > 1).then(|| {
                    div().flex().child(
                        Button::new(PICK_MORE, tr("pick_more", "Other ideas"))
                            .variant(Variant::Secondary)
                            .icon("arrows-clockwise", 20.)
                            .on_click(Handler::new(move |_, cx| {
                                DIALOG.with(|dialog| {
                                    if let Some(dialog) = dialog.borrow_mut().as_mut() {
                                        dialog.kind = Kind::Pick {
                                            time,
                                            skip: skip + 1,
                                        };
                                    }
                                });
                                redraw(cx);
                            }))
                            .render(window),
                    )
                }))
                .into_any_element()
        })
    })
}

fn render_remove(
    entry: Entry,
    busy: bool,
    motion: &ModalMotion,
    window: &mut Window,
) -> Option<AnyElement> {
    let uninstaller = matches!(entry.removal, Removal::Uninstaller(_));
    let fill = |text: SharedString| -> SharedString {
        text.replace("{{game}}", &entry.title)
            .replace("{{size}}", &size_label(entry.bytes))
            .into()
    };
    let description = if uninstaller {
        fill(tr(
            "space_uninstall_description",
            "{{game}}'s own uninstaller opens. It frees about {{size}}.",
        ))
    } else if entry.download && entry.installed {
        fill(tr(
            "space_download_description",
            "What was downloaded to install {{game}} is deleted ({{size}}). The installed game stays.",
        ))
    } else {
        fill(tr(
            "space_files_description",
            "The files of {{game}} are deleted ({{size}}). It stays in the library, and you can download it again.",
        ))
    };
    ConfirmationModal {
        layer_id: ASK_LAYER.into(),
        title: fill(tr("space_title", "Free {{size}}?")),
        description,
        confirm_label: if uninstaller {
            tr("space_uninstall", "Uninstall")
        } else {
            tr("space_delete", "Delete")
        },
        cancel_label: crate::big_picture::components::exact("Cancel"),
        on_close: closer(),
        on_confirm: Handler::new(move |_, cx| run_removal(entry.clone(), cx)),
        loading: busy,
        danger: true,
        close_on_backdrop: true,
        style: confirmation::style(window),
        power_buttons: false,
    }
    .render(motion, window)
}

fn run_removal(entry: Entry, cx: &mut App) {
    if hydra_core::test_mode::block("free space") {
        return;
    }
    if crate::services::games::is_running_now(&entry.key) {
        DIALOG.with(|dialog| dialog.borrow_mut().take());
        crate::big_picture::components::toast::show_warning(
            tr("space_running", "Close the game first").to_string(),
            hydra_bp_data::toast::ToastOptions {
                message: Some(entry.title),
                ..Default::default()
            },
            cx,
        );
        redraw(cx);
        return;
    }
    let started = DIALOG.with(|dialog| {
        dialog
            .borrow_mut()
            .as_mut()
            .is_some_and(|dialog| !std::mem::replace(&mut dialog.busy, true))
    });
    if !started {
        return;
    }
    redraw(cx);
    let done = |result: Result<(), String>, title: String, cx: &mut App| {
        DIALOG.with(|dialog| dialog.borrow_mut().take());
        if let Err(error) = result {
            log::warn!("storage: {title}: {error}");
            crate::big_picture::components::toast::show_error(
                tr("space_failed", "It could not be removed").to_string(),
                hydra_bp_data::toast::ToastOptions {
                    message: Some(title),
                    ..Default::default()
                },
                cx,
            );
        }
        game_space::stale();
        game_space::refresh();
        crate::big_picture::library::reload(cx);
        crate::shell::reload_library(cx);
        redraw(cx);
    };
    let title = entry.title.clone();
    match entry.removal {
        Removal::Uninstaller(path) => crate::ui_thread::spawn(
            "storage-uninstall",
            move || {
                crate::services::setup_file::run(&path)?;
                // Inno's uninstaller goes on in a copy of itself: the size
                // is measured once its own file is gone
                for _ in 0..120 {
                    if !path.exists() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                Ok(())
            },
            move |result, cx| done(result, title, cx),
        ),
        _ => {
            // this very game's files, not its group's main one's
            let remove = crate::services::epic::removal(&entry.key, false);
            crate::ui_thread::spawn(
                "storage-remove",
                move || remove(&crate::app::db()),
                move |result, cx| done(result, title, cx),
            );
        }
    }
}

fn render_no_room(
    size: u64,
    free: u64,
    go_on: Rc<dyn Fn(&mut App)>,
    motion: &ModalMotion,
    window: &mut Window,
) -> Option<AnyElement> {
    ConfirmationModal {
        layer_id: ASK_LAYER.into(),
        title: tr("no_room_title", "It does not fit"),
        description: tr(
            "no_room_description",
            "The download takes {{size}} and there are {{free}} free, and installing it takes more. Settings \u{203a} Storage shows what you can delete.",
        )
        .replace("{{size}}", &size_label(size))
        .replace("{{free}}", &size_label(free))
        .into(),
        confirm_label: tr("no_room_go_on", "Download anyway"),
        cancel_label: crate::big_picture::components::exact("Cancel"),
        on_close: closer(),
        on_confirm: Handler::new(move |window, cx| {
            close(true, window, cx);
            let go_on = go_on.clone();
            cx.defer(move |cx| go_on(cx));
        }),
        loading: false,
        danger: false,
        close_on_backdrop: true,
        style: confirmation::style(window),
        power_buttons: false,
    }
    .render(motion, window)
}
