import { mount } from 'svelte';
import OverlayApp from './OverlayApp.svelte';
import { trackHover } from './app/hover';
import './styles/tokens.css';
import './styles/base.css';
import './styles/controls.css';
import './styles/overlay.css';

trackHover();

mount(OverlayApp, {
    target: document.getElementById('overlay')!,
});
