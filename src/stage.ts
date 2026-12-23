// The overlay as the app shows it: the subtitle box with the toolbar and the settings
// panel floating over it. Those are windows of their own in the app, placed by
// overlay_chrome.rs; here one page stands in for the window system. Browser preview
// and scripts/record-demo.mjs only, never built.
import { mount } from 'svelte';
import OverlayApp from './OverlayApp.svelte';
import OverlayChromeApp from './OverlayChromeApp.svelte';
import { trackHover } from './app/hover';
import { trackKeyboard } from './app/keyboard';
import type { OverlayPanel } from './app/types';
import { onOverlayPanel, setOverlayPanel } from './core/runtime.js';
import './styles/tokens.css';
import './styles/base.css';
import './styles/controls.css';
import './styles/overlay.css';
import './styles/chrome.css';
import './styles/stage.css';

trackKeyboard();
trackHover();

const toolbar = document.getElementById('toolbar')!;
const panel = document.getElementById('panel')!;

mount(OverlayApp, { target: document.getElementById('overlay')! });
mount(OverlayChromeApp, { target: toolbar, props: { view: 'toolbar' } });
mount(OverlayChromeApp, { target: panel, props: { view: 'panel' } });

// panel_frame in overlay_chrome.rs with room to spare: the panel rests on the toolbar.
new ResizeObserver(() => {
    panel.style.bottom = `calc(100% + ${toolbar.offsetHeight}px)`;
}).observe(toolbar);

// set_panel in overlay_chrome.rs: a closed panel stays up for its exit.
let closing = 0;
void onOverlayPanel((open: OverlayPanel | null) => {
    clearTimeout(closing);
    if (open) panel.hidden = false;
    else closing = window.setTimeout(() => (panel.hidden = true), 100);
});

// The global click monitor's part: a press anywhere but on the controls closes the panel.
document.addEventListener('pointerdown', (event) => {
    const target = event.target as Node;
    if (!toolbar.contains(target) && !panel.contains(target)) void setOverlayPanel(null);
});
