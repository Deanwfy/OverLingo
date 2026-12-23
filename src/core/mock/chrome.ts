// Which panel is open, which the Rust side keeps and announces to both control windows;
// in the browser preview every control lives in one page.
import type { OverlayPanel } from '../../app/types';

type Listener = (panel: OverlayPanel | null) => void;

const listeners = new Set<Listener>();

export async function setOverlayPanel(panel: OverlayPanel | null) {
    for (const handler of listeners) handler(panel);
}

export async function onOverlayPanel(handler: Listener) {
    listeners.add(handler);
    return () => listeners.delete(handler);
}

type RecordListener = (saved: boolean) => void;

const recordListeners = new Set<RecordListener>();

export function announceRecord(saved: boolean) {
    for (const handler of recordListeners) handler(saved);
}

export async function onOverlayRecordClosed(handler: RecordListener) {
    recordListeners.add(handler);
    return () => recordListeners.delete(handler);
}
