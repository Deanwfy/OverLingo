// WebKit counts a clicked <select> as :focus-visible, so its focus ring is drawn from
// here instead: the root carries `data-keys` while Tab was the last thing used.
export function trackKeyboard() {
    const root = document.documentElement;
    addEventListener('keydown', (event) => {
        if (event.key === 'Tab') root.dataset.keys = '';
    }, true);
    addEventListener('pointerdown', () => delete root.dataset.keys, true);
}
