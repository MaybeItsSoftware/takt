// What every settings page is laid out with.

import type { ComponentChildren } from 'preact';

/** A group of settings under a heading. */
export function Group(props: { title?: string; children: ComponentChildren }) {
  return (
    <section class="settings-group">
      {props.title ? <h3>{props.title}</h3> : null}
      {props.children}
    </section>
  );
}

/** One setting: its name, and the control that changes it. */
export function Setting(props: { label: string; children: ComponentChildren }) {
  return (
    <div class="setting">
      <span class="setting-name">{props.label}</span>
      <div class="setting-control">{props.children}</div>
    </div>
  );
}
