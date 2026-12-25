import { Channel, invoke as invokeNative, isTauri } from '@tauri-apps/api/core';
import { emitTo, listen } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
const native = isTauri();
// The browser preview's fake backend only exists in dev builds; production builds drop it.
const mock = !native && import.meta.env.DEV ? import('./mock/index.ts') : null;
// `listen` hears an event whichever window it was sent to; this one only what was sent here.
const listenHere = (event, handler) => getCurrentWebviewWindow().listen(event, handler);

export async function invoke(command, args = {}) {
    return native ? invokeNative(command, args) : (await mock).invoke(command, args);
}

export async function subscribeController(surface, handler) {
    if (!native) return (await mock).subscribeController(surface, handler);
    const channel = new Channel();
    channel.onmessage = handler;
    await invokeNative('subscribe_controller', { surface, onEvent: channel });
    return () => {
        channel.onmessage = null;
    };
}

export async function sendControllerAction(request) {
    return native
        ? invokeNative('controller_action', { request })
        : (await mock).sendControllerAction(request);
}

// `page` names where the main window should land; without one it stays where it was.
// `packs` asks the services page for an engine's language packs, some of them wanted.
export async function showSettingsWindow(page = null, packs = null) {
    if (native) await invokeNative('show_settings_window', { page, packs });
}

export async function onMainPage(handler) {
    if (!native) return (await mock).onMainPage(handler);
    return listen('main://page', event => handler(...event.payload));
}

export async function onOverlayOutsideClick(handler) {
    if (!native) return () => {};
    return listen('overlay://outside-click', () => handler());
}

export async function onOverlayPointerHover(handler) {
    // The browser preview has no native cursor polling; pretend the pointer rests on the
    // controls so the toolbar cannot disappear for good.
    if (!native) {
        handler(true);
        return () => {};
    }
    return listenHere('overlay://pointer-hover', event => handler(Boolean(event.payload)));
}

// Cursor position inside one of the subtitle window's webviews, null once it leaves; the
// preview reports its own pointer the same way.
export async function onOverlayPointerAt(handler) {
    if (native) return listenHere('overlay://pointer-at', event => handler(event.payload));
    const moved = event => handler([event.clientX, event.clientY]);
    const left = () => handler(null);
    document.addEventListener('pointermove', moved);
    document.documentElement.addEventListener('pointerleave', left);
    return () => {
        document.removeEventListener('pointermove', moved);
        document.documentElement.removeEventListener('pointerleave', left);
    };
}

export async function setOverlayInteractiveHeight(height) {
    if (native) await invokeNative('set_overlay_interactive_height', { height: Math.ceil(height) });
}

// One panel at a time; null closes whichever is open.
export async function setOverlayPanel(panel) {
    if (native) await invokeNative('set_overlay_panel', { panel });
    else await (await mock).setOverlayPanel(panel);
}

// The panel window stays hidden until it hears this, so it never shows what it held before.
// Answers with nothing when that panel is no longer the one asked for.
export async function overlayPanelDrawn({ panel, width, height }) {
    return native ? invokeNative('overlay_panel_drawn', { panel, width, height }) : { below: false, generation: 0 };
}

// The panel window is shown transparent and only made visible once this says its
// webview has painted the panel there.
export async function overlayPanelPainted(generation) {
    if (native) await invokeNative('overlay_panel_painted', { generation });
}

export async function setOverlayChromeSize({ width, height }) {
    if (native) await invokeNative('set_overlay_chrome_size', { width, height });
}

// Moves the subtitle window, or resizes it from a corner (`ne`, ...); the backend
// follows the cursor itself between begin and end.
export async function dragOverlay(begin, edge = null) {
    if (native) await invokeNative('drag_overlay', { begin, edge });
}

// The panels share a window of their own, so which one is open is kept by the backend
// and announced to both control windows.
export async function onOverlayPanel(handler) {
    if (!native) return (await mock).onOverlayPanel(handler);
    return listen('overlay://panel', event => handler(event.payload ?? null));
}

// A box dragged near the middle of its screen is held there, and says so for as long.
export async function onOverlayCentred(handler) {
    if (!native) return () => {};
    return listen('overlay://centred', event => handler(Boolean(event.payload)));
}

// Keeps the toolbar up while it has something to say, wherever the cursor is.
export async function setOverlayNoting(noting) {
    if (native) await invokeNative('set_overlay_noting', { noting });
}

// A stopped session's record was written (true) or could not be (false).
export async function onOverlayRecordClosed(handler) {
    if (!native) return (await mock).onOverlayRecordClosed(handler);
    return listen('overlay://record-closed', event => handler(Boolean(event.payload)));
}

// The global click monitor only sees other apps' windows; a click on the subtitles has
// to tell the panel window itself.
export async function dismissOverlayChrome() {
    if (native) await emitTo('overlay-panel', 'overlay://outside-click');
}

// Routed through the opener plugin rather than `window.open`, which a webview with no
// browser chrome cannot service. Allowed destinations are pinned in capabilities.
export async function openExternal(url) {
    if (native) await invokeNative('plugin:opener|open_url', { url });
    else window.open(url, '_blank', 'noopener');
}

export async function getAutostartStatus() {
    return native ? invokeNative('get_autostart_status') : (await mock).getAutostartStatus();
}

export async function setAutostartEnabled(enabled) {
    return native
        ? invokeNative('set_autostart_enabled', { enabled })
        : (await mock).setAutostartEnabled(enabled);
}

export async function openAutostartSettings() {
    if (native) await invokeNative('open_autostart_settings');
}

// Mirrored by the updater endpoint in tauri.conf.json and the opener allowlist in
// capabilities/default.json.
export const REPOSITORY_URL = 'https://github.com/Deanwfy/OverLingo';

export async function getUpdateStatus() {
    return native ? invokeNative('update_status') : (await mock).getUpdateStatus();
}

export async function onUpdateStatus(handler) {
    if (!native) return () => {};
    return listen('updates://status', event => handler(event.payload));
}

// The tray's update entry, which opens this window on whatever it just announced.
export async function onUpdateFocus(handler) {
    if (!native) return () => {};
    return listen('updates://focus', () => handler());
}

export async function checkForUpdates() {
    if (native) await invokeNative('check_for_updates');
}

export async function setAutoCheckUpdates(enabled) {
    if (native) await invokeNative('set_auto_check_updates', { enabled });
}

export async function downloadUpdate() {
    if (native) await invokeNative('download_update');
}

export async function installUpdate() {
    if (native) await invokeNative('install_update');
}
