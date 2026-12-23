//! Dragging a page with a finger (the handheld layout). Windows hands a
//! touch over as the mouse, so a drag moved nothing and its end was a click:
//! here a press that moves up or down scrolls what is under it, goes on a
//! little when let go, and does not press what it ends on. Sideways belongs
//! to the carousels.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use gpui::{Pixels, Point, ScrollHandle, Window, point, px};

use super::with;

/// How far a finger moves before the press is a drag.
const SLOP: f32 = 9.;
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
    /// A sideways drag: not for here.
    left: bool,
    last_y: f32,
    /// The last moves, for the speed at the end.
    moves: Vec<(Instant, f32)>,
}

struct Glide {
    handle: ScrollHandle,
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
pub fn down(position: Point<Pixels>) {
    DRAGGED.with(|dragged| dragged.set(false));
    GLIDE.with(|glide| glide.borrow_mut().take());
    if !crate::big_picture::handheld::enabled() {
        return;
    }
    let mut boxes: Vec<(f32, ScrollHandle)> = with(|nav| {
        nav.scrolls
            .values()
            .filter(|entry| entry.bounds.contains(&position) && can_scroll(&entry.handle))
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
            left: false,
            last_y: f32::from(position.y),
            moves: Vec::new(),
        })
    });
}

fn shift(handle: &ScrollHandle, by: f32) -> bool {
    let offset = handle.offset();
    let bottom = -f32::from(handle.max_offset().y).abs();
    let y = (f32::from(offset.y) + by).clamp(bottom, 0.);
    let moved = (y - f32::from(offset.y)).abs() > 0.01;
    if moved {
        handle.set_offset(point(offset.x, px(y)));
    }
    moved
}

/// The pointer moved with the button held: true while it drags the page.
pub fn moved(position: Point<Pixels>, held: bool, window: &mut Window) -> bool {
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
        if press.dragging.is_none() && !press.left {
            let dx = f32::from(position.x - press.start.x).abs();
            let dy = f32::from(position.y - press.start.y);
            if dx.max(dy.abs()) < SLOP {
                return false;
            }
            if dx > dy.abs() {
                press.left = true;
                return false;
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
                press.left = true;
                return false;
            }
            super::scroll::cancel_all();
            DRAGGED.with(|dragged| dragged.set(true));
        }
        let Some(handle) = &press.dragging else {
            return false;
        };
        let by = y - press.last_y;
        press.last_y = y;
        let now = Instant::now();
        press.moves.push((now, y));
        press
            .moves
            .retain(|(at, _)| now.duration_since(*at) < Duration::from_millis(110));
        if shift(handle, by) {
            window.refresh();
        }
        true
    })
}

/// The release: a quick drag goes on.
pub fn up(window: &mut Window) {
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
        let moved = shift(&glide.handle, glide.speed * seconds);
        glide.speed *= SLOWING.powf(seconds);
        let going = (moved || seconds < 0.001) && glide.speed.abs() > 24.;
        if !going {
            *slot = None;
        }
        going
    });
    if going {
        window.request_animation_frame();
    }
}
