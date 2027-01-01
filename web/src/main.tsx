import { render } from 'preact';
import { start } from './client';
import { App } from './ui/app';
import './style.css';

start();
render(<App />, document.getElementById('app')!);
