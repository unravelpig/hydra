//! Dragging a page with a finger (the handheld layout). Windows hands a
//! touch over as the mouse, so a drag moved nothing and its end was a click:
//! here a press that moves up or down scrolls what is under it, goes on a
//! little when let go, and does not press what it ends on. Sideways moves the
//! row under it; the carousels do it themselves.
//!
//! It listens to the window itself, before every element (see
//! [`listeners`]): what is under the finger, a card, a switch, a text field,
//! must not decide whether the page moves.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollHandle, Styled, Window, point, px,
};

use super::with;

/// How far a finger moves before the press is a drag.
const SLOP: f32 = 9.;
/// A press that went this far is no tap, whatever is under it.
const NOT_A_TAP: f32 = 24.;
/// A drag that began sideways on a row turns into the page's after this much,
/// and only when it is clearly up or down.
const TURN: f32 = 36.;
/// The speed that is worth going on with, in pixels a second.
const MIN_SPEED: f32 = 90.;
const MAX_SPEED: f32 = 5200.;
/// How fast it slows down: the speed left after a second.
const SLOWING: f32 = 0.045;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    Up,
    Side,
}

impl Axis {
    fn of(self, at: Point<Pixels>) -> f32 {
        f32::from(match self {
            Axis::Up => at.y,
            Axis::Side => at.x,
        })
    }

    /// How far the box scrolls, without sign.
    fn room(self, handle: &ScrollHandle) -> f32 {
        let max = handle.max_offset();
        self.of(point(max.x, max.y)).abs()
    }
}

struct Press {
    start: Point<Pixels>,
    /// The scroll boxes under the press, the innermost first.
    boxes: Vec<ScrollHandle>,
    /// The box under it that scrolls sideways.
    side: Option<ScrollHandle>,
    dragging: Option<(ScrollHandle, Axis)>,
    /// The press is on a carousel's row, which moves sideways.
    row: bool,
    /// A sideways drag on a row: not for here, unless it turns.
    left: bool,
    /// Where the finger and the box were when the drag began.
    from: (f32, f32),
    /// The last moves, for the speed at the end.
    moves: Vec<(Instant, f32)>,
}

struct Glide {
    handle: ScrollHandle,
    axis: Axis,
    /// Where it is, between two pixels of the screen too.
    at: f32,
    speed: f32,
    last: Instant,
}

thread_local! {
    static PRESS: RefCell<Option<Press>> = const { RefCell::new(None) };
    static GLIDE: RefCell<Option<Glide>> = const { RefCell::new(None) };
    /// The press that just ended was a drag: its click is not one.
    static DRAGGED: Cell<bool> = const { Cell::new(false) };
}

/// The click being handled ends a drag.
pub fn dragged() -> bool {
    DRAGGED.with(Cell::get)
}

/// A finger is moving the page.
pub fn dragging() -> bool {
    PRESS.with(|press| {
        press
            .borrow()
            .as_ref()
            .is_some_and(|press| press.dragging.is_some())
    })
}

/// The open layer is a window over the page (the keyboard is not one: the
/// page moves over it).
fn page_covered(layer: Option<&str>) -> bool {
    layer.is_some_and(|layer| {
        layer != hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID
            && layer != hydra_bp_nav::virtual_keyboard::VIRTUAL_KEYBOARD_LAYER_ID
    })
}

/// A press (the left button, or a finger).
fn down(position: Point<Pixels>) {
    DRAGGED.with(|dragged| dragged.set(false));
    GLIDE.with(|glide| glide.borrow_mut().take());
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    let layer = super::active_layer_id();
    // a window over the page: the page behind it stays where it is
    let covered = page_covered(layer.as_deref());
    let found = |axis: Axis| {
        let mut boxes: Vec<(f32, ScrollHandle)> = with(|nav| {
            // only what is on the screen: a page left behind keeps its box, in
            // the same place as the one that shows
            let under: Vec<_> = nav
                .scrolls
                .values()
                .filter(|entry| {
                    entry.drawn == nav.drawn
                        && entry.bounds.contains(&position)
                        && axis.room(&entry.handle) > 1.
                        && !(covered
                            && entry.layer.as_deref()
                                == Some(hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID))
                })
                .collect();
            // the open window's own boxes first
            let own = layer.is_some() && under.iter().any(|entry| entry.layer == layer);
            under
                .into_iter()
                .filter(|entry| !own || entry.layer == layer)
                .map(|entry| {
                    let size = entry.bounds.size;
                    (
                        f32::from(size.width) * f32::from(size.height),
                        entry.handle.clone(),
                    )
                })
                .collect()
        });
        boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
        boxes
            .into_iter()
            .map(|(_, handle)| handle)
            .collect::<Vec<_>>()
    };
    let boxes = found(Axis::Up);
    let side = found(Axis::Side).into_iter().next();
    PRESS.with(|press| {
        *press.borrow_mut() = Some(Press {
            start: position,
            boxes,
            row: side.is_some(),
            side,
            dragging: None,
            left: false,
            from: (0., 0.),
            moves: Vec::new(),
        })
    });
}

/// The press is on a row that moves sideways.
pub fn on_row() {
    PRESS.with(|press| {
        if let Some(press) = press.borrow_mut().as_mut() {
            press.row = true;
        }
    })
}

/// The press belongs to an element that follows it itself.
pub fn own() {
    PRESS.with(|press| press.borrow_mut().take());
}

/// A press outside an open menu closed it: in the handheld layout, where a
/// finger has little else to aim at, what is under it stays unpressed.
pub fn only_closes(cx: &mut App) {
    if crate::big_picture::handheld::enabled() {
        own();
        cx.stop_propagation();
    }
}

/// The press moves sideways, and no box goes with it: a slider's drag. The
/// press is the slider's from here on.
pub fn take_sideways() -> bool {
    PRESS.with(|press| {
        let mut slot = press.borrow_mut();
        let taken = slot
            .as_ref()
            .is_some_and(|press| press.left && press.dragging.is_none());
        if taken {
            *slot = None;
        }
        taken
    })
}

/// Moves the box to `to`, inside its ends and on a whole pixel of the screen
/// (between two, every cover would be drawn again). Whether it moved, and
/// whether an end stopped it.
fn move_to(handle: &ScrollHandle, axis: Axis, to: f32, scale: f32) -> (bool, bool) {
    let offset = handle.offset();
    let inside = to.clamp(-axis.room(handle), 0.);
    let snapped = super::scroll::snap(inside, scale);
    let moved = (snapped - axis.of(offset)).abs() > 0.01;
    if moved {
        handle.set_offset(match axis {
            Axis::Up => point(offset.x, px(snapped)),
            Axis::Side => point(px(snapped), offset.y),
        });
    }
    (moved, inside != to)
}

/// The pointer moved with the button held: true while it drags the page.
fn moved(position: Point<Pixels>, held: bool, window: &mut Window) -> bool {
    PRESS.with(|press| {
        let mut slot = press.borrow_mut();
        if !held {
            // let go outside the window
            *slot = None;
            return false;
        }
        let Some(press) = slot.as_mut() else {
            return false;
        };
        if press.dragging.is_none() {
            let dx = f32::from(position.x - press.start.x).abs();
            let dy = f32::from(position.y - press.start.y);
            if dx.max(dy.abs()) >= NOT_A_TAP {
                // (where nothing moves too: it opens nothing)
                DRAGGED.with(|dragged| dragged.set(true));
            }
            press.dragging = match way(dx, dy.abs(), press.row, press.left) {
                Way::Unknown => return false,
                Way::Sideways => {
                    press.left = true;
                    press.side.clone().map(|handle| (handle, Axis::Side))
                }
                // the innermost box that can still go that way
                Way::Page => press
                    .boxes
                    .iter()
                    .find(|handle| {
                        let at = f32::from(handle.offset().y);
                        if dy > 0. {
                            at < -0.5
                        } else {
                            at > 0.5 - Axis::Up.room(handle)
                        }
                    })
                    .or(press.boxes.last())
                    .cloned()
                    .map(|handle| (handle, Axis::Up)),
            };
            let Some((handle, axis)) = &press.dragging else {
                return false;
            };
            press.left = false;
            press.from = (axis.of(press.start), axis.of(handle.offset()));
            super::scroll::cancel_all();
            DRAGGED.with(|dragged| dragged.set(true));
        }
        let Some((handle, axis)) = &press.dragging else {
            return false;
        };
        let at = axis.of(position);
        let to = press.from.1 + at - press.from.0;
        let now = Instant::now();
        press.moves.push((now, at));
        press
            .moves
            .retain(|(at, _)| now.duration_since(*at) < Duration::from_millis(110));
        let (moved, stopped) = move_to(handle, *axis, to, window.scale_factor());
        if stopped {
            // past the end: the way back starts at once
            press.from = (at, axis.of(handle.offset()));
        }
        if moved {
            window.refresh();
        }
        true
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Too short to tell.
    Unknown,
    /// The row's.
    Sideways,
    /// The page's.
    Page,
}

/// Whose a drag of `dx`, `dy` (both without sign) is. A thumb draws an arc:
/// where nothing moves sideways, any drag that goes up or down is the page's.
fn way(dx: f32, dy: f32, row: bool, left: bool) -> Way {
    if !row {
        return if dy >= SLOP { Way::Page } else { Way::Unknown };
    }
    if left {
        return if dy >= TURN && dy > dx * 1.5 {
            Way::Page
        } else {
            Way::Sideways
        };
    }
    if dx.max(dy) < SLOP {
        Way::Unknown
    } else if dx > dy {
        Way::Sideways
    } else {
        Way::Page
    }
}

/// The window's own listeners, before any element's: put it first in the
/// window's root.
pub fn listeners() -> AnyElement {
    gpui::canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, _, _| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    down(event.position);
                }
            });
            window.on_mouse_event(|event: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Capture {
                    let held = event.pressed_button == Some(MouseButton::Left);
                    moved(event.position, held, window);
                }
            });
            window.on_mouse_event(|event: &MouseUpEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    up(window);
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// Ends the release of a drag before any element's click: put it last in the
/// window's root, over everything (the clicks are told last to first).
pub fn guard() -> AnyElement {
    gpui::deferred(
        gpui::canvas(
            |_, _, _| (),
            |_, _, window, _| {
                window.on_mouse_event(|event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && dragged()
                        // (a text field being written in ends its selection)
                        && with(|nav| nav.input.blur_editable.is_none())
                    {
                        cx.stop_propagation();
                        window.refresh();
                    }
                });
            },
        )
        .absolute()
        .size_0(),
    )
    .priority(1000)
    .into_any_element()
}

/// The release: a quick drag goes on.
fn up(window: &mut Window) {
    let Some(press) = PRESS.with(|press| press.borrow_mut().take()) else {
        return;
    };
    let Some((handle, axis)) = press.dragging else {
        return;
    };
    let now = Instant::now();
    let recent = press
        .moves
        .last()
        .is_some_and(|(at, _)| now.duration_since(*at) < Duration::from_millis(60));
    let (Some((first_at, first_y)), Some((last_at, last_y)), true) =
        (press.moves.first(), press.moves.last(), recent)
    else {
        return;
    };
    let seconds = last_at.duration_since(*first_at).as_secs_f32();
    if seconds < 0.012 {
        return;
    }
    let speed = ((last_y - first_y) / seconds).clamp(-MAX_SPEED, MAX_SPEED);
    if speed.abs() < MIN_SPEED {
        return;
    }
    GLIDE.with(|glide| {
        *glide.borrow_mut() = Some(Glide {
            at: axis.of(handle.offset()),
            handle,
            axis,
            speed,
            last: now,
        })
    });
    window.refresh();
}

/// Moves what still glides, once a frame.
pub fn tick(window: &mut Window) {
    let going = GLIDE.with(|glide| {
        let mut slot = glide.borrow_mut();
        let Some(glide) = slot.as_mut() else {
            return false;
        };
        let now = Instant::now();
        let seconds = now.duration_since(glide.last).as_secs_f32().min(0.05);
        glide.last = now;
        glide.at += glide.speed * seconds;
        let (_, stopped) = move_to(&glide.handle, glide.axis, glide.at, window.scale_factor());
        glide.speed *= SLOWING.powf(seconds);
        let going = !stopped && glide.speed.abs() > 24.;
        if !going {
            *slot = None;
        }
        going
    });
    if going {
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumbs_arc_moves_the_page() {
        // sideways first, up after: the page's, where there is no row
        assert_eq!(way(12., 4., false, false), Way::Unknown);
        assert_eq!(way(16., 10., false, false), Way::Page);
        // a tap that trembles is a tap
        assert_eq!(way(4., 6., false, false), Way::Unknown);
    }

    #[test]
    fn a_window_holds_the_page_behind_it() {
        use hydra_bp_nav::virtual_keyboard::VIRTUAL_KEYBOARD_LAYER_ID;
        assert!(!page_covered(None));
        assert!(!page_covered(Some(
            hydra_bp_nav::layout::BIG_PICTURE_APP_LAYER_ID
        )));
        assert!(!page_covered(Some(VIRTUAL_KEYBOARD_LAYER_ID)));
        assert!(page_covered(Some("game-executable-picker")));
    }

    #[test]
    fn a_row_keeps_its_sideways_drags() {
        assert_eq!(way(12., 4., true, false), Way::Sideways);
        assert_eq!(way(4., 12., true, false), Way::Page);
        assert_eq!(way(60., 30., true, true), Way::Sideways);
        // it turned: the page's
        assert_eq!(way(20., 50., true, true), Way::Page);
    }
}
