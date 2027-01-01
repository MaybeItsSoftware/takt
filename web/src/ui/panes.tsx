// Dialogs opened from menus, which are gone by the time one is drawn: the
// menu hands over what to draw, and this draws it.

import { X } from 'lucide-preact';
import { Fragment, type ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { Ask, IconButton, NameDialog } from './parts';

type Draw = (close: () => void) => ComponentChildren;

let open: { draw: Draw; id: number } | null = null;
let count = 0;
const watchers = new Set<() => void>();
const changed = () => watchers.forEach((watcher) => watcher());

export function openPane(draw: Draw): void {
  count += 1;
  open = { draw, id: count };
  changed();
}

export const askName = (
  title: string,
  action: string,
  onName: (name: string) => void,
  value = '',
): void =>
  openPane((close) => (
    <NameDialog title={title} action={action} value={value} onName={onName} onClose={close} />
  ));

export const askFirst = (
  title: string,
  text: string,
  confirm: string,
  onConfirm: () => void,
): void =>
  openPane((close) => (
    <Ask title={title} text={text} confirm={confirm} onConfirm={onConfirm} onClose={close} />
  ));

/** Where they are drawn, once. */
export function Panes() {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
  if (!open) return null;
  const mine = open;
  const close = () => {
    // One opened from another is left alone when the first finishes closing.
    if (open !== mine) return;
    open = null;
    changed();
  };
  return <Fragment key={mine.id}>{mine.draw(close)}</Fragment>;
}

/** A dialog with more in it than a question. */
export function Pane(props: {
  title: string;
  onClose: () => void;
  children: ComponentChildren;
  /** Buttons along the bottom. */
  foot?: ComponentChildren;
}) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => box.current?.showModal(), []);
  return (
    <dialog ref={box} class="ask pane" onClose={props.onClose} aria-label={props.title}>
      <div class="pane-head">
        <h2>{props.title}</h2>
        <IconButton icon={X} label="Close" onClick={() => box.current?.close()} />
      </div>
      <div class="pane-body">{props.children}</div>
      {props.foot ? <div class="buttons">{props.foot}</div> : null}
    </dialog>
  );
}
