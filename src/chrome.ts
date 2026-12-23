import { mount } from 'svelte';
import OverlayChromeApp from './OverlayChromeApp.svelte';
import { trackHover } from './app/hover';
import { trackKeyboard } from './app/keyboard';
import './styles/tokens.css';
import './styles/base.css';
import './styles/controls.css';
import './styles/chrome.css';

trackKeyboard();
trackHover();

mount(OverlayChromeApp, {
    target: document.getElementById('chrome')!,
});
