use crate::geometry::Rect;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// The toolbar and the panels are separate windows attached to the overlay, so they
/// stay above it and follow it. Keeping them out of the subtitle window lets the box
/// shrink without squeezing them; keeping them apart lets a panel appear without
/// resizing the toolbar's window, which the webview cannot repaint in step with.
pub const TOOLBAR_LABEL: &str = "overlay-chrome";
pub const PANEL_LABEL: &str = "overlay-panel";
pub const LABELS: [&str; 2] = [TOOLBAR_LABEL, PANEL_LABEL];
pub const OVERLAY_LABEL: &str = "overlay";
const PANEL_EVENT: &str = "overlay://panel";
/// A stopped session's record was written (`true`) or could not be (`false`).
const RECORD_EVENT: &str = "overlay://record-closed";
/// A press anywhere but on the controls: the panel closes on it like a popover.
pub const OUTSIDE_CLICK_EVENT: &str = "overlay://outside-click";
/// Mirrors the overlay window's minimum size in tauri.conf.json, in CSS pixels; resizing
/// is done by overlay_drag.rs, not by the window system, so it enforces the bounds too.
pub(super) const MIN_WIDTH: f64 = 520.0;
pub(super) const MIN_HEIGHT: f64 = 140.0;

/// Where the control windows are, when they are on screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChromeFrames {
    pub toolbar: Option<Rect>,
    pub panel: Option<Rect>,
}

impl ChromeFrames {
    pub fn map(self, f: impl Fn(Rect) -> Rect) -> ChromeFrames {
        ChromeFrames {
            toolbar: self.toolbar.map(&f),
            panel: self.panel.map(&f),
        }
    }
}

/// The two panels the toolbar opens. They share one window, which draws whichever was
/// asked for last.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Panel {
    Translation,
    Settings,
}

/// Content sizes reported by the toolbar and panel webviews, in `LABELS` order, in
/// CSS pixels.
static SIZES: Mutex<[(f64, f64); 2]> = Mutex::new([(0.0, 0.0); 2]);
/// The panel asked for. Its window shows a moment later, once the webview has drawn it.
static PANEL: Mutex<Asked> = Mutex::new(Asked {
    panel: None,
    generation: 0,
});

struct Asked {
    panel: Option<Panel>,
    /// Goes up with every change, so what was put off for an earlier one can tell it is stale.
    generation: u64,
}

impl Asked {
    /// The new generation, when asking for `panel` is a change.
    fn ask(&mut self, panel: Option<Panel>) -> Option<u64> {
        if self.panel == panel {
            return None;
        }
        self.panel = panel;
        self.generation += 1;
        Some(self.generation)
    }
}

/// What the panel webview hears of its showing.
#[derive(Serialize)]
pub struct Shown {
    /// For want of room above the toolbar: the webview opens the panel from that side.
    below: bool,
    /// Handed back with `overlay_panel_painted`.
    generation: u64,
}

/// How long a panel that was shown may wait, unseen, for `overlay_panel_painted`.
const PAINT_LIMIT: std::time::Duration = std::time::Duration::from_millis(250);
/// The panel's exit in chrome.css (`panel-out`).
const CLOSE_TIME: std::time::Duration = std::time::Duration::from_millis(100);

/// The window's outer bounds in screen coordinates.
pub fn bounds(window: &WebviewWindow) -> Option<Rect> {
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let (x, y) = to_screen(window, f64::from(position.x), f64::from(position.y));
    let (width, height) = to_screen(window, f64::from(size.width), f64::from(size.height));
    Some(Rect {
        x,
        y,
        width,
        height,
    })
}

/// Physical pixels, as the window system reports positions and sizes, to screen
/// coordinates. Those are points on macOS, where AppKit's global space is logical, and
/// physical pixels on Windows, where monitors of different scale share only the
/// physical grid: a logical value there is only meaningful together with the window
/// it was scaled for, and windows change scale as they move.
#[cfg(target_os = "macos")]
pub fn to_screen(window: &WebviewWindow, x: f64, y: f64) -> (f64, f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    (x / scale, y / scale)
}

#[cfg(not(target_os = "macos"))]
pub fn to_screen(_window: &WebviewWindow, x: f64, y: f64) -> (f64, f64) {
    (x, y)
}

/// Screen units per CSS pixel of the window's webview, for sizes and slack that are
/// measured in CSS pixels.
#[cfg(target_os = "macos")]
pub fn screen_scale(_window: &WebviewWindow) -> f64 {
    1.0
}

#[cfg(not(target_os = "macos"))]
pub fn screen_scale(window: &WebviewWindow) -> f64 {
    window.scale_factor().unwrap_or(1.0)
}

/// On macOS a child window is ordered in whenever its parent is, so the windows are
/// only attached once they are meant to be seen (see `attach`); Windows needs the owner
/// relation from the start for z-order and takes no such liberty.
pub fn create(app: &AppHandle, overlay: &WebviewWindow) -> tauri::Result<[WebviewWindow; 2]> {
    let build = |label: &str, url: &str| {
        let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
            .title("OverLingo Controls")
            .inner_size(1.0, 1.0)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .accept_first_mouse(true);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.parent(overlay)?;
        #[cfg(target_os = "macos")]
        let _ = overlay;
        builder.build()
    };
    Ok([
        build(TOOLBAR_LABEL, "chrome.html")?,
        build(PANEL_LABEL, "chrome.html?view=panel")?,
    ])
}

pub fn panel_open() -> bool {
    PANEL.lock().is_ok_and(|asked| asked.panel.is_some())
}

/// Whether nothing else has been asked for since.
fn stands(generation: u64) -> bool {
    PANEL
        .lock()
        .is_ok_and(|asked| asked.generation == generation)
}

pub fn announce_record(app: &AppHandle, saved: bool) {
    let _ = app.emit_to(TOOLBAR_LABEL, RECORD_EVENT, saved);
}

/// `None` closes whichever panel is open.
#[tauri::command]
pub fn set_overlay_panel(app: AppHandle, panel: Option<Panel>) {
    set_panel(&app, panel);
    super::overlay_pointer::update(&app);
}

#[tauri::command]
pub fn set_overlay_chrome_size(window: WebviewWindow, width: f64, height: f64) {
    let Some(index) = LABELS.iter().position(|label| *label == window.label()) else {
        return;
    };
    if let Ok(mut sizes) = SIZES.lock() {
        sizes[index] = (width, height);
    }
    // An open panel whose content grew or shrank is framed again around it.
    let resized_panel = window.label() == PANEL_LABEL && panel_open();
    place_all(
        window.app_handle(),
        resized_panel || cfg!(not(target_os = "macos")),
    );
}

/// The panel webview has drawn `panel`, at this size. Only now is the window shown: it
/// still holds the last panel's content and frame when a new one is asked for. Shown,
/// but not yet seen: a hidden webview paints nothing, so its window comes back with the
/// picture it was put away with, and stays transparent until `overlay_panel_painted`.
/// Nothing is shown, and nothing answered, for a panel no longer asked for.
#[tauri::command]
pub fn overlay_panel_drawn(app: AppHandle, panel: Panel, width: f64, height: f64) -> Option<Shown> {
    if let Ok(mut sizes) = SIZES.lock() {
        sizes[1] = (width, height);
    }
    let generation = match PANEL.lock() {
        Ok(asked) if asked.panel == Some(panel) => asked.generation,
        _ => return None,
    };
    let below = place_all(&app, true);
    if let Some(window) = app.get_webview_window(PANEL_LABEL) {
        set_alpha(&window, 0.0);
        show_over_box(&app, &window);
        attach(&app, &window);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(PAINT_LIMIT).await;
            unveil_panel(&app, generation);
        });
    }
    super::overlay_pointer::update(&app);
    Some(Shown { below, generation })
}

/// The panel webview has painted what it reported drawn, its window being on screen.
#[tauri::command]
pub fn overlay_panel_painted(app: AppHandle, generation: u64) {
    unveil_panel(&app, generation);
}

/// Only in the generation it was shown for: a late report or time limit would light up
/// a panel on its way out, or the next one before it is painted.
fn unveil_panel(app: &AppHandle, generation: u64) {
    if !stands(generation) {
        return;
    }
    if let Some(window) = app.get_webview_window(PANEL_LABEL) {
        set_alpha(&window, 1.0);
    }
}

#[cfg(target_os = "macos")]
fn set_alpha(window: &WebviewWindow, alpha: f64) {
    use objc2_app_kit::NSWindow;

    let Ok(raw_window) = window.ns_window() else {
        return;
    };
    let raw_window = raw_window as usize;
    let _ = window.run_on_main_thread(move || unsafe {
        (*(raw_window as *mut NSWindow)).setAlphaValue(alpha);
    });
}

#[cfg(not(target_os = "macos"))]
fn set_alpha(_window: &WebviewWindow, _alpha: f64) {}

/// Both windows learn about it through the same event, so the toolbar's buttons and the
/// panel agree whoever asked. Another panel hides the window until `overlay_panel_drawn`.
pub fn set_panel(app: &AppHandle, panel: Option<Panel>) {
    let changed = PANEL.lock().ok().and_then(|mut asked| asked.ask(panel));
    if let Some((window, generation)) = app.get_webview_window(PANEL_LABEL).zip(changed) {
        if panel.is_some() {
            let _ = window.hide();
        } else {
            // Closing, it is left up for its exit, unless it was asked for again meanwhile.
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(CLOSE_TIME).await;
                if stands(generation) {
                    let _ = window.hide();
                }
            });
        }
        // The pointer watcher must stop counting the panel's area as hovered.
        place(app);
    }
    // The subtitle box hears it too: it previews its settings while their panel is open.
    for label in LABELS.into_iter().chain([OVERLAY_LABEL]) {
        let _ = app.emit_to(label, PANEL_EVENT, panel);
    }
}

pub fn set_always_on_top(app: &AppHandle, on_top: bool) {
    for label in LABELS {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_always_on_top(on_top);
        }
    }
}

/// The toolbar is shown and hidden with the cursor by the pointer watcher; here both
/// windows only have to leave the screen with the overlay and be back in place when it
/// returns.
pub fn set_visible(app: &AppHandle, visible: bool) {
    if visible {
        place(app);
        return;
    }
    set_panel(app, None);
    // The panel gets no exit when the box itself goes.
    for label in LABELS {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
}

/// The overlay may have moved while the toolbar was hidden, so it is placed afresh; on
/// macOS ordering a child window out also detaches it from its parent, so it is attached
/// again or it would stop following the overlay.
pub fn reveal(app: &AppHandle) {
    let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) else {
        return;
    };
    place(app);
    show_over_box(app, &toolbar);
    attach(app, &toolbar);
}

/// Shown without being made key: `show` would hand focus back and forth between the
/// control windows, and a panel that loses focus while opening reads as closed again.
/// Ordered just above the subtitle box and not to the front: an unpinned box that sits
/// under another window must stay there when the cursor passes over where it is.
#[cfg(target_os = "macos")]
fn show_over_box(app: &AppHandle, window: &WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowOrderingMode};

    let Ok(raw_window) = window.ns_window() else {
        return;
    };
    let overlay = app
        .get_webview_window(OVERLAY_LABEL)
        .and_then(|overlay| overlay.ns_window().ok());
    let (raw_window, overlay) = (raw_window as usize, overlay.map(|window| window as usize));
    let _ = window.run_on_main_thread(move || unsafe {
        let native_window = &*(raw_window as *mut NSWindow);
        match overlay {
            Some(overlay) => native_window.orderWindow_relativeTo(
                NSWindowOrderingMode::Above,
                (*(overlay as *mut NSWindow)).windowNumber(),
            ),
            None => native_window.orderFront(None),
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn show_over_box(_app: &AppHandle, window: &WebviewWindow) {
    let _ = window.show();
}

pub fn conceal(app: &AppHandle) {
    if let Some(toolbar) = app.get_webview_window(TOOLBAR_LABEL) {
        let _ = toolbar.hide();
    }
}

#[cfg(target_os = "macos")]
fn attach(app: &AppHandle, child: &WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowOrderingMode};

    let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) else {
        return;
    };
    let (Ok(parent), Ok(child_window)) = (overlay.ns_window(), child.ns_window()) else {
        return;
    };
    let (parent, child_window) = (parent as usize, child_window as usize);
    let _ = child.run_on_main_thread(move || unsafe {
        let parent = &*(parent as *mut NSWindow);
        let child = &*(child_window as *mut NSWindow);
        if child.parentWindow().is_none() {
            parent.addChildWindow_ordered(child, NSWindowOrderingMode::Above);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn attach(_app: &AppHandle, _child: &WebviewWindow) {}

/// Centres the toolbar over the box. The panel is only positioned when it opens or
/// changes size (above the toolbar when the screen allows, so it does not cover the
/// subtitles) and then stays where the user saw it appear, like a popover; on macOS it
/// rides along with the overlay as a child window, elsewhere it has to be moved along.
pub fn place(app: &AppHandle) {
    place_all(app, cfg!(not(target_os = "macos")));
}

/// Says whether the panel's place is below the toolbar.
fn place_all(app: &AppHandle, move_panel: bool) -> bool {
    let Some(overlay) = app.get_webview_window(OVERLAY_LABEL) else {
        return false;
    };
    let Some(subtitle_box) = bounds(&overlay) else {
        return false;
    };
    let sizes = SIZES.lock().map(|sizes| *sizes).unwrap_or_default();
    let work_area = overlay
        .current_monitor()
        .ok()
        .flatten()
        .as_ref()
        .map(work_area);
    // The webviews report CSS pixels; each window is scaled by its own monitor.
    let scaled = |window: &Option<WebviewWindow>, (width, height): (f64, f64)| {
        let scale = window.as_ref().map_or(1.0, screen_scale);
        (width * scale, height * scale)
    };
    let toolbar = app.get_webview_window(TOOLBAR_LABEL);
    let panel = app.get_webview_window(PANEL_LABEL);
    let [toolbar_size, panel_size] = sizes;
    let toolbar_frame = toolbar_frame(subtitle_box, scaled(&toolbar, toolbar_size));
    let panel_frame = panel_frame(toolbar_frame, scaled(&panel, panel_size), work_area);
    let mut frames = ChromeFrames::default();
    if let Some(toolbar) = toolbar {
        if toolbar_frame.width > 0.0 && toolbar_frame.height > 0.0 {
            set_frame(&toolbar, toolbar_frame);
            frames.toolbar = Some(toolbar_frame);
        }
    }
    if let Some(panel) = panel {
        if move_panel && panel_frame.width > 0.0 && panel_frame.height > 0.0 {
            set_frame(&panel, panel_frame);
            if panel_open() {
                frames.panel = Some(panel_frame);
            }
        } else if panel_open() {
            frames.panel = bounds(&panel);
        }
    }
    super::overlay_pointer::set_chrome_frames(subtitle_box, frames);
    panel_frame.y > toolbar_frame.y
}

pub(super) fn work_area(monitor: &tauri::Monitor) -> Rect {
    let area = monitor.work_area();
    screen_rect(monitor, area.position, area.size)
}

/// The whole screen, menu bar and Dock included.
pub(super) fn screen_area(monitor: &tauri::Monitor) -> Rect {
    screen_rect(monitor, *monitor.position(), *monitor.size())
}

fn screen_rect(
    monitor: &tauri::Monitor,
    position: tauri::PhysicalPosition<i32>,
    size: tauri::PhysicalSize<u32>,
) -> Rect {
    // Monitors report physical pixels; screen coordinates are points on macOS.
    let scale = if cfg!(target_os = "macos") {
        monitor.scale_factor()
    } else {
        1.0
    };
    Rect {
        x: f64::from(position.x) / scale,
        y: f64::from(position.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
    }
}

/// Growing upwards means the top edge moves as the height changes; done as two calls the
/// window would show a frame hanging below the toolbar first, so AppKit gets both at once.
#[cfg(target_os = "macos")]
pub fn set_frame(window: &WebviewWindow, frame: Rect) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSScreen, NSWindow};
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    let Ok(raw_window) = window.ns_window() else {
        return;
    };
    let raw_window = raw_window as usize;
    let _ = window.run_on_main_thread(move || unsafe {
        let marker = MainThreadMarker::new().expect("main thread");
        let Some(screen) = NSScreen::screens(marker).firstObject() else {
            return;
        };
        let screen_height = screen.frame().size.height;
        let native_window = &*(raw_window as *mut NSWindow);
        native_window.setFrame_display(
            NSRect::new(
                NSPoint::new(frame.x, screen_height - frame.y - frame.height),
                NSSize::new(frame.width, frame.height),
            ),
            true,
        );
    });
}

#[cfg(not(target_os = "macos"))]
pub fn set_frame(window: &WebviewWindow, frame: Rect) {
    let _ = window.set_size(tauri::PhysicalSize::new(
        frame.width.round() as u32,
        frame.height.round() as u32,
    ));
    set_origin(window, frame.x, frame.y);
}

#[cfg(target_os = "macos")]
pub(super) fn set_origin(window: &WebviewWindow, x: f64, y: f64) {
    let _ = window.set_position(tauri::LogicalPosition::new(x, y));
}

#[cfg(not(target_os = "macos"))]
pub(super) fn set_origin(window: &WebviewWindow, x: f64, y: f64) {
    let _ = window.set_position(tauri::PhysicalPosition::new(
        x.round() as i32,
        y.round() as i32,
    ));
}

/// Always sits on the middle of the box's top edge, even off screen: the box itself can
/// be dragged back by its rim, and moving the toolbar about would only make it hard to
/// find. Its width never changes, so neither does where its buttons are.
fn toolbar_frame(subtitle_box: Rect, (width, height): (f64, f64)) -> Rect {
    Rect {
        x: subtitle_box.x + (subtitle_box.width - width) / 2.0,
        y: subtitle_box.y - height,
        width,
        height,
    }
}

/// Centred on the toolbar, which is centred on the box, and pushed back inside the
/// screen at either side. Above the toolbar, so the subtitles stay in view while their
/// size and backdrop are being set; below it, over the box, only when the screen ends
/// too soon.
fn panel_frame(toolbar: Rect, (width, height): (f64, f64), work_area: Option<Rect>) -> Rect {
    let top = work_area.map_or(f64::MIN, |area| area.y);
    let left = work_area.map_or(f64::MIN, |area| area.x);
    let right = work_area.map_or(f64::MAX, |area| area.x + area.width);
    let above = toolbar.y - height;
    let y = if above >= top {
        above
    } else {
        toolbar.y + toolbar.height
    };
    Rect {
        x: (toolbar.x + (toolbar.width - width) / 2.0)
            .min(right - width)
            .max(left),
        y,
        width,
        height,
    }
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
        y: 25.0,
        width: 1440.0,
        height: 875.0,
    };
    const TOOLBAR: (f64, f64) = (246.0, 56.0);
    const PANEL: (f64, f64) = (612.0, 310.0);

    #[test]
    fn centres_the_toolbar_over_the_box() {
        let toolbar = toolbar_frame(BOX, TOOLBAR);
        assert_eq!((toolbar.x, toolbar.y), (377.0, 544.0));
        let high = toolbar_frame(Rect { y: 10.0, ..BOX }, TOOLBAR);
        assert_eq!(high.y, -46.0);
    }

    #[test]
    fn only_a_change_in_the_panel_asked_for_starts_a_generation() {
        let mut asked = Asked {
            panel: None,
            generation: 0,
        };
        let opened = asked.ask(Some(Panel::Translation)).unwrap();
        // A refused start asks for the open panel again: its unveiling must still stand.
        assert_eq!(asked.ask(Some(Panel::Translation)), None);
        assert_eq!(asked.generation, opened);
        assert!(asked.ask(None).is_some_and(|closed| closed != opened));
    }

    #[test]
    fn opens_the_panel_above_the_toolbar_and_centred_on_it() {
        let toolbar = toolbar_frame(BOX, TOOLBAR);
        let panel = panel_frame(toolbar, PANEL, Some(SCREEN));
        assert_eq!((panel.x, panel.y), (500.0 - 306.0, 544.0 - 310.0));
    }

    #[test]
    fn opens_the_panel_below_the_toolbar_near_the_top() {
        let toolbar = toolbar_frame(Rect { y: 300.0, ..BOX }, TOOLBAR);
        let panel = panel_frame(toolbar, PANEL, Some(SCREEN));
        assert_eq!(panel.y, 300.0);
    }

    #[test]
    fn keeps_the_panel_on_screen_on_the_left() {
        let toolbar = toolbar_frame(
            Rect {
                x: 10.0,
                width: 520.0,
                ..BOX
            },
            TOOLBAR,
        );
        let panel = panel_frame(toolbar, PANEL, Some(SCREEN));
        assert_eq!(panel.x, 0.0);
    }

    #[test]
    fn keeps_the_panel_on_screen_on_the_right() {
        let toolbar = toolbar_frame(Rect { x: 900.0, ..BOX }, TOOLBAR);
        let panel = panel_frame(toolbar, PANEL, Some(SCREEN));
        assert_eq!(panel.x + panel.width, SCREEN.width);
    }

    #[test]
    fn insets_a_rect_on_every_side() {
        let inner = BOX.inset(8.0);
        assert_eq!(inner.x, 108.0);
        assert_eq!(inner.width, 784.0);
        assert!(BOX.contains(102.0, 602.0));
        assert!(!inner.contains(102.0, 602.0));
    }
}
