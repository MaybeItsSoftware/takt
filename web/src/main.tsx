import { render } from 'preact';
import { start } from './client';
import { App } from './ui/app';
import './style.css';
import './css/focus.css';
import './css/lists.css';
import './css/details.css';
import './css/app.css';
import './css/outside.css';

start();
// The dev server's files aren't the built ones it keeps.
if (import.meta.env.PROD) {
  navigator.serviceWorker?.register('/sw.js').catch((error: unknown) => {
    console.warn('takt: the page isn’t kept for offline', error);
  });
}
render(<App />, document.getElementById('app')!);
