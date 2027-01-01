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
render(<App />, document.getElementById('app')!);
