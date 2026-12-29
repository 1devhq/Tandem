import { mount } from 'svelte';
import '@xterm/xterm/css/xterm.css';
import './app.css';
import App from './App.svelte';
import TvpOverlayApp from './components/TvpOverlayApp.svelte';

const target = document.getElementById('app');

if (!target) {
  throw new Error('Root mount element #app was not found.');
}

const isOverlay =
  typeof window !== 'undefined' &&
  new URLSearchParams(window.location.search).get('overlay') === '1';

if (isOverlay) {
  document.documentElement.classList.add('tvp-overlay-mode');
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
  mount(TvpOverlayApp, { target });
} else {
  mount(App, { target });
}
