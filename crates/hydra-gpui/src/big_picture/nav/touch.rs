//! Dragging a page with a finger (the handheld layout). Windows hands a
//! touch over as the mouse, so a drag moved nothing and its end was a click:
//! here a press that moves up or down scrolls what is under it, goes on a
//! little when let go, and does not press what it ends on. Sideways belongs
//! to the carousels.
//!
//! It listens to the window itself, before every element (see
//! [`listeners`]): what is under the finger, a card, a switch, a text field,
//! must not decide whether the page moves.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollHandle, Styled, Window, point, px,
};

use super::with;

/// How far a finger moves before the press is a drag.
const SLOP: f32 = 9.;
/// A drag that began sideways on a row turns into the page's after this much,
/// and only when it is clearly up or down.
const TURN: f32 = 36.;
/// The speed that is worth going on with, in pixels a second.
const MIN_SPEED: f32 = 90.;
const MAX_SPEED: f32 = 5200.;
/// How fast it slows down: the speed left after a second.
const SLOWING: f32 = 0.045;

struct Press {
    start: Point<Pixels>,
    /// The scroll boxes under the press, the innermost first.
    boxes: Vec<ScrollHandle>,
    dragging: Option<ScrollHandle>,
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

fn can_scroll(handle: &ScrollHandle) -> bool {
    f32::from(handle.max_offset().y).abs() > 1.
}

/// A press (the left button, or a finger).
fn down(position: Point<Pixels>) {
    DRAGGED.with(|dragged| dragged.set(false));
    GLIDE.with(|glide| glide.borrow_mut().take());
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    let layer = super::active_layer_id();
    let mut boxes: Vec<(f32, ScrollHandle)> = with(|nav| {
        // only what is on the screen: a page left behind keeps its box, in
        // the same place as the one that shows
        let under: Vec<_> = nav
            .scrolls
            .values()
            .filter(|entry| {
                entry.drawn == nav.drawn
                    && entry.bounds.contains(&position)
                    && can_scroll(&entry.handle)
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
    PRESS.with(|press| {
        *press.borrow_mut() = Some(Press {
            start: position,
            boxes: boxes.into_iter().map(|(_, handle)| handle).collect(),
            dragging: None,
            row: false,
            left: false,
            from: (f32::from(position.y), 0.),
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

/// Moves the box to `y`, inside its ends and on a whole pixel of the screen
/// (between two, every cover would be drawn again). Whether it moved, and
/// whether an end stopped it.
fn move_to(handle: &ScrollHandle, y: f32, scale: f32) -> (bool, bool) {
    let offset = handle.offset();
    let bottom = -f32::from(handle.max_offset().y).abs();
    let inside = y.clamp(bottom, 0.);
    let snapped = super::scroll::snap(inside, scale);
    let moved = (snapped - f32::from(offset.y)).abs() > 0.01;
    if moved {
        handle.set_offset(point(offset.x, px(snapped)));
    }
    (moved, inside != y)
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
        let y = f32::from(position.y);
        if press.dragging.is_none() {
            let dx = f32::from(position.x - press.start.x).abs();
            let dy = f32::from(position.y - press.start.y);
            match way(dx, dy.abs(), press.row, press.left) {
                Way::Unknown => return false,
                Way::Sideways => {
                    press.left = true;
                    return false;
                }
                Way::Page => {}
            }
            // the innermost box that can still go that way
            press.dragging = press
                .boxes
                .iter()
                .find(|handle| {
                    let at = f32::from(handle.offset().y);
                    let bottom = -f32::from(handle.max_offset().y).abs();
                    if dy > 0. { at < -0.5 } else { at > bottom + 0.5 }
                })
                .or(press.boxes.last())
                .cloned();
            if press.dragging.is_none() {
                return false;
            }
            press.left = false;
            press.from.1 = press
                .dragging
                .as_ref()
                .map_or(0., |handle| f32::from(handle.offset().y));
            super::scroll::cancel_all();
            DRAGGED.with(|dragged| dragged.set(true));
        }
        let Some(handle) = &press.dragging else {
            return false;
        };
        let to = press.from.1 + y - press.from.0;
        let now = Instant::now();
        press.moves.push((now, y));
        press
            .moves
            .retain(|(at, _)| now.duration_since(*at) < Duration::from_millis(110));
        let (moved, stopped) = move_to(handle, to, window.scale_factor());
        if stopped {
            // past the end: the way back starts at once
            press.from = (y, f32::from(handle.offset().y));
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

/// The release: a quick drag goes on.
fn up(window: &mut Window) {
    let Some(press) = PRESS.with(|press| press.borrow_mut().take()) else {
        return;
    };
    let Some(handle) = press.dragging else {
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
            at: f32::from(handle.offset().y),
            handle,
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
        let (_, stopped) = move_to(&glide.handle, glide.at, window.scale_factor());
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
    fn a_row_keeps_its_sideways_drags() {
        assert_eq!(way(12., 4., true, false), Way::Sideways);
        assert_eq!(way(4., 12., true, false), Way::Page);
        assert_eq!(way(60., 30., true, true), Way::Sideways);
        // it turned: the page's
        assert_eq!(way(20., 50., true, true), Way::Page);
    }
}
