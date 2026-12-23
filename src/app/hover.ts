import { onOverlayPointerAt } from '../core/runtime.js';

/**
 * :hover drawn by hand, as `.hover` on the button under the cursor, from the position the
 * backend reports: the subtitle window's webviews are shown without focus, where WebKit
 * neither tracks the mouse nor clears the :hover a click left behind.
 */
export function trackHover() {
    let hovered: Element | null = null;
    void onOverlayPointerAt((point: [number, number] | null) => {
        const next = point ? document.elementFromPoint(point[0], point[1])?.closest('button') ?? null : null;
        if (next === hovered) return;
        hovered?.classList.remove('hover');
        next?.classList.add('hover');
        hovered = next;
    });
}
