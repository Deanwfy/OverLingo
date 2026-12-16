// The panel's open state, which the Rust side keeps and announces to both control
// windows; in the browser preview every control lives in one page.

type Listener = (open: boolean) => void;

const listeners = new Set<Listener>();
let open = false;

export async function setOverlaySettingsOpen(next: boolean) {
    open = Boolean(next);
    for (const handler of listeners) handler(open);
}

export async function onOverlaySettingsOpen(handler: Listener) {
    listeners.add(handler);
    return () => listeners.delete(handler);
}
