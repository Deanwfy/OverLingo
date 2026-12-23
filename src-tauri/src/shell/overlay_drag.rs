//! Moves and resizes the subtitle box from its handles. The webview only says when a press
//! starts and ends, and the pointer watcher follows the cursor in between: WebKit's screen
//! coordinates are relative to the window's own screen and jump when the box changes display.

use super::overlay_chrome::{
    bounds, place, screen_area, screen_scale, set_frame, set_origin, to_screen, MIN_HEIGHT,
    MIN_WIDTH, OVERLAY_LABEL,
};
use crate::geometry::Rect;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The box is being held on the middle of its screen (`true`) or let go of again.
const CENTRED_EVENT: &str = "overlay://centred";
/// How near the middle of the screen the box's own has to come to be held there, in CSS
/// pixels.
const SNAP: f64 = 12.0;
/// How fast the cursor may be going for the box to be caught there, in CSS pixels a
/// second: any faster and it is on its way somewhere else.
const SNAP_SPEED: f64 = 300.0;

/// Which of the box's edges a handle moves; the opposite ones stay put.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edge {
    north: bool,
    south: bool,
    east: bool,
    west: bool,
}

impl Edge {
    /// `n`, `sw`, ... as the handles in overlay.css are named.
    fn named(name: &str) -> Edge {
        Edge {
            north: name.contains('n'),
            south: name.contains('s'),
            east: name.contains('e'),
            west: name.contains('w'),
        }
    }
}

#[derive(Clone)]
struct Drag {
    /// `None` moves the box, an edge resizes it.
    edge: Option<Edge>,
    origin: Rect,
    cursor: (f64, f64),
    /// Every screen, whole: what the box is centred on is the picture, not the work area.
    screens: Vec<Rect>,
    /// Where the cursor was last seen to move and when, and how fast it was going.
    seen: ((f64, f64), Instant),
    speed: f64,
}

static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
static CENTRED: AtomicBool = AtomicBool::new(false);

/// Moves from the box's rim or the toolbar's gaps, resizes from the corners.
#[tauri::command]
pub fn drag_overlay(app: AppHandle, edge: Option<String>, begin: bool) {
    let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) else {
        return;
    };
    // Window queries from a command wait on the main thread, which may itself be in a
    // cursor callback waiting for `DRAG`, so the lock is only taken once they are done.
    let next = if begin {
        let (Some(origin), Ok(cursor)) = (bounds(&overlay), app.cursor_position()) else {
            return;
        };
        let cursor = to_screen(&overlay, cursor.x, cursor.y);
        Some(Drag {
            edge: edge.as_deref().map(Edge::named),
            origin,
            cursor,
            seen: (cursor, Instant::now()),
            speed: 0.0,
            screens: app
                .available_monitors()
                .map(|monitors| monitors.iter().map(screen_area).collect())
                .unwrap_or_default(),
        })
    } else {
        None
    };
    if let Ok(mut drag) = DRAG.lock() {
        *drag = next;
    }
    if !begin {
        set_centred(&app, false);
        place(&app);
        if let Some(frame) = bounds(&overlay) {
            super::overlay_frame::report(&app, frame);
        }
    }
}

pub fn dragging() -> bool {
    DRAG.lock().is_ok_and(|drag| drag.is_some())
}

/// `x`, `y`: the cursor in screen coordinates.
pub fn drag_to(app: &AppHandle, x: f64, y: f64) {
    let now = Instant::now();
    let Some(drag) = DRAG.lock().ok().and_then(|mut drag| {
        let drag = drag.as_mut()?;
        // The same spot reported again says nothing about how fast it was reached.
        if drag.seen.0 != (x, y) {
            drag.speed = speed(drag.seen.0, (x, y), now.duration_since(drag.seen.1));
            drag.seen = ((x, y), now);
        }
        Some(drag.clone())
    }) else {
        return;
    };
    let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) else {
        return;
    };
    let (dx, dy) = (x - drag.cursor.0, y - drag.cursor.1);
    let scale = screen_scale(&overlay);
    match drag.edge {
        None => {
            let frame = Rect {
                x: drag.origin.x + dx,
                y: drag.origin.y + dy,
                ..drag.origin
            };
            // Caught only at a pace that says it is being placed, then kept at any pace
            // until it is pulled clear.
            let held = centred(frame, &drag.screens, SNAP * scale)
                .filter(|_| CENTRED.load(Ordering::Relaxed) || drag.speed <= SNAP_SPEED * scale);
            set_centred(app, held.is_some());
            set_origin(&overlay, held.unwrap_or(frame.x), frame.y);
        }
        Some(edge) => {
            let min = (MIN_WIDTH * scale, MIN_HEIGHT * scale);
            set_frame(&overlay, resized(drag.origin, edge, dx, dy, min));
        }
    }
}

/// The box draws a guide down its middle for as long as it is held, and catching it is
/// felt on a trackpad that can say so.
fn set_centred(app: &AppHandle, centred: bool) {
    if CENTRED.swap(centred, Ordering::Relaxed) != centred {
        let _ = app.emit_to(OVERLAY_LABEL, CENTRED_EVENT, centred);
        if centred {
            tap();
        }
    }
}

#[cfg(target_os = "macos")]
fn tap() {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
        NSHapticFeedbackPerformer,
    };

    NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
        NSHapticFeedbackPattern::Alignment,
        NSHapticFeedbackPerformanceTime::Now,
    );
}

#[cfg(not(target_os = "macos"))]
fn tap() {}

/// In screen units a second.
fn speed(from: (f64, f64), to: (f64, f64), elapsed: Duration) -> f64 {
    (to.0 - from.0).hypot(to.1 - from.1) / elapsed.as_secs_f64().max(0.001)
}

/// Where `frame` would sit centred on the screen its middle is over, if it is within
/// `reach` of that already.
fn centred(frame: Rect, screens: &[Rect], reach: f64) -> Option<f64> {
    let middle = (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
    let screen = screens
        .iter()
        .find(|screen| screen.contains(middle.0, middle.1))?;
    let x = screen.x + (screen.width - frame.width) / 2.0;
    ((x - frame.x).abs() <= reach).then_some(x)
}

fn resized(start: Rect, edge: Edge, dx: f64, dy: f64, min: (f64, f64)) -> Rect {
    let mut frame = start;
    if edge.east {
        frame.width = (start.width + dx).max(min.0);
    }
    if edge.west {
        frame.width = (start.width - dx).max(min.0);
        frame.x = start.x + start.width - frame.width;
    }
    if edge.south {
        frame.height = (start.height + dy).max(min.1);
    }
    if edge.north {
        frame.height = (start.height - dy).max(min.1);
        frame.y = start.y + start.height - frame.height;
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect {
        x: 100.0,
        y: 600.0,
        width: 800.0,
        height: 200.0,
    };
    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };
    const SECOND: Rect = Rect {
        x: 1440.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    const MIN: (f64, f64) = (MIN_WIDTH, MIN_HEIGHT);

    #[test]
    fn resizes_from_any_edge_and_keeps_the_opposite_one() {
        let east = resized(BOX, Edge::named("e"), 50.0, 0.0, MIN);
        assert_eq!((east.x, east.width), (100.0, 850.0));
        let west = resized(BOX, Edge::named("w"), 50.0, 0.0, MIN);
        assert_eq!((west.x, west.width), (150.0, 750.0));
        let corner = resized(BOX, Edge::named("nw"), -20.0, -30.0, MIN);
        assert_eq!((corner.x, corner.y), (80.0, 570.0));
        assert_eq!((corner.width, corner.height), (820.0, 230.0));
        let small = resized(BOX, Edge::named("se"), -900.0, -900.0, MIN);
        assert_eq!((small.width, small.height), (MIN_WIDTH, MIN_HEIGHT));
        let pinned = resized(BOX, Edge::named("nw"), 900.0, 900.0, MIN);
        assert_eq!(pinned.x + pinned.width, 900.0);
        assert_eq!(pinned.y + pinned.height, 800.0);
    }

    #[test]
    fn holds_a_box_near_the_middle_of_its_screen() {
        let screens = [SCREEN, SECOND];
        // Centred on the first screen at x = 320.
        assert_eq!(
            centred(Rect { x: 330.0, ..BOX }, &screens, 12.0),
            Some(320.0)
        );
        assert_eq!(
            centred(Rect { x: 309.0, ..BOX }, &screens, 12.0),
            Some(320.0)
        );
        assert_eq!(centred(Rect { x: 333.0, ..BOX }, &screens, 12.0), None);
        assert_eq!(centred(BOX, &screens, 12.0), None);
    }

    #[test]
    fn measures_how_fast_the_cursor_is_going() {
        let pace = |distance: f64, millis: u64| {
            speed((0.0, 0.0), (distance, 0.0), Duration::from_millis(millis))
        };
        // 4 units in a 60 Hz frame is slow enough to be caught, 20 is not.
        assert!(pace(4.0, 16) <= SNAP_SPEED);
        assert!(pace(20.0, 16) > SNAP_SPEED);
        assert_eq!(speed((0.0, 0.0), (3.0, 4.0), Duration::from_secs(1)), 5.0);
        // Two reports in the same instant do not divide by nothing.
        assert!(pace(1.0, 0).is_finite());
    }

    #[test]
    fn centres_on_the_screen_the_box_is_over() {
        let screens = [SCREEN, SECOND];
        // The second screen's middle is at x = 2400.
        assert_eq!(
            centred(Rect { x: 1995.0, ..BOX }, &screens, 12.0),
            Some(2000.0)
        );
        // Between screens, or off them all, nothing holds it.
        assert_eq!(centred(Rect { x: 5000.0, ..BOX }, &screens, 12.0), None);
        assert_eq!(centred(Rect { x: 320.0, ..BOX }, &[], 12.0), None);
    }
}
