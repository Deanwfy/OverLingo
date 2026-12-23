import { mount } from 'svelte';
import App from './App.svelte';
import { trackKeyboard } from './app/keyboard';
import './styles/tokens.css';
import './styles/base.css';
import './styles/controls.css';
import './styles/shell.css';
import './styles/services.css';
import './styles/history.css';
import './styles/dialog.css';

trackKeyboard();

mount(App, {
    target: document.getElementById('app')!,
});
