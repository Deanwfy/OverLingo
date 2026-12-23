const DURATION = 280;
const running = new WeakMap<HTMLElement, Animation>();

export function reducedMotion() {
    return matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * Takes elements from where they stand to where a change leaves them, at whatever width
 * it leaves them. Called before the change; what it returns is called once the change is
 * in the document. Only elements `resizable` (asked before and after) change width in
 * motion: the rest take their new size at once and are only moved.
 */
export function glide(elements: HTMLElement[], resizable: (element: HTMLElement) => boolean) {
    const from = elements.map(element => ({
        element,
        rect: element.getBoundingClientRect(),
        resizable: resizable(element),
    }));
    return () => {
        // The one curve everything else moves on (tokens.css).
        const easing = getComputedStyle(document.documentElement).getPropertyValue('--ease').trim() || 'ease-out';
        const moved = from.filter(({ element }) => element.isConnected);
        for (const { element } of moved) {
            running.get(element)?.cancel();
            element.classList.remove('gliding');
        }
        const to = moved.map(({ element }) => element.getBoundingClientRect());
        const resized = moved.map((entry, index) =>
            entry.resizable && resizable(entry.element) && Math.abs(to[index].width - entry.rect.width) >= 1);
        // A width in motion moves its neighbours with it, so the slide starts from where
        // everything stands at the old widths, not from where it ends up.
        const setWidths = (width: (index: number) => string) => moved.forEach(({ element }, index) => {
            if (resized[index]) element.style.width = width(index);
        });
        setWidths(index => `${moved[index].rect.width}px`);
        const start = moved.map(({ element }) => element.getBoundingClientRect());
        setWidths(() => '');
        moved.forEach(({ element, rect }, index) => {
            const [x, y] = [rect.left - start[index].left, rect.top - start[index].top];
            if (!x && !y && !resized[index]) return;
            const width = (value: number) => (resized[index] ? { width: `${value}px` } : {});
            const animation = element.animate([
                { transform: `translate(${x}px, ${y}px)`, ...width(rect.width) },
                { transform: 'none', ...width(to[index].width) },
            ], { duration: DURATION, easing });
            running.set(element, animation);
            element.classList.add('gliding');
            animation.onfinish = () => element.classList.remove('gliding');
        });
    };
}
