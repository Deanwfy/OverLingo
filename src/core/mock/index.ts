// Fake backend for the browser preview (`npm run dev:web`), where there is no Tauri.
// runtime.js loads it only in dev builds when isTauri() is false.
//
// It is demo data, not a simulator: it plays no backend rule. What it returns is typed by
// the same types the app reads, so a change to those shapes fails the type check here.

export { getAutostartStatus, getUpdateStatus, invoke, setAutostartEnabled } from './commands';
export { onOverlayPanel, onOverlayRecordClosed, setOverlayPanel } from './chrome';
export { onMainPage, sendControllerAction, subscribeController } from './controller';
