// What opens over the whole page, from a key, the palette or a button: one at
// a time, each drawn by its own component.

import type { ComponentChildren } from 'preact';
import { createPortal } from 'preact/compat';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import type { Sidebar, TaskDetail } from '../types';
import { edit, moveToList } from './actions';
import { AddForm } from './addform';
import { HistoryList } from './history';
import { keepInside, NameDialog, Options } from './parts';
import { Find } from './palette';
import { go } from './router';
import { useListOptions } from './row';

export type Overlay =
  | { kind: 'palette'; lists?: boolean }
  | { kind: 'history' }
  | { kind: 'add'; text?: string; listId?: string; today?: boolean }
  | { kind: 'move'; task: string }
  | { kind: 'name'; make: 'list' | 'folder' }
  | { kind: 'name'; make: 'rename'; id: string };

let open: Overlay | null = null;
const watchers = new Set<() => void>();

export function show(next: Overlay | null): void {
  open = next;
  watchers.forEach((watcher) => watcher());
}

/** Drawn once, by the app's frame. */
export function Overlays() {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    // From the Add shortcut on an installed Takt's icon.
    const url = new URL(location.href);
    if (url.searchParams.has('add')) {
      url.searchParams.delete('add');
      history.replaceState(history.state, '', url);
      show({ kind: 'add', today: true });
    }
    return () => void watchers.delete(watcher);
  }, []);
  const close = () => show(null);
  switch (open?.kind) {
    case 'palette':
      return (
        <Panel label="Find" class="palette" onClose={close}>
          <Find lists={open.lists} onDone={close} />
        </Panel>
      );
    case 'history':
      return (
        <Panel label="History" class="history" onClose={close}>
          <h2>History</h2>
          <HistoryList onDone={close} />
        </Panel>
      );
    case 'add':
      return (
        <Panel label="Add a task" class="add-form" onClose={close}>
          <AddForm text={open.text} listId={open.listId} today={open.today} onDone={close} />
        </Panel>
      );
    case 'move':
      return <Move task={open.task} onClose={close} />;
    case 'name':
      return <Name {...open} onClose={close} />;
    default:
      return null;
  }
}

/** A panel over the page, which keeps the keyboard until it is closed. Not
 * the browser's own modal: what it opens in turn has to lie above it. */
export function Panel(props: {
  label: string;
  class: string;
  onClose: () => void;
  children: ComponentChildren;
}) {
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const inside = panel.current;
    (
      inside?.querySelector<HTMLElement>('[data-first]') ??
      inside?.querySelector<HTMLElement>('input, textarea, button')
    )?.focus();
    return () => {
      // Unless what was chosen has taken the keyboard already.
      setTimeout(() => document.activeElement === document.body && before?.focus());
    };
  }, []);
  return createPortal(
    <div class="layer panel-layer" onClick={props.onClose}>
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={props.label}
        class={`over-page ${props.class}`}
        onClick={(event) => event.stopPropagation()}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === 'Escape') {
            event.preventDefault();
            props.onClose();
          }
          if (event.key === 'Tab') keepInside(event, panel);
        }}
      >
        {props.children}
      </div>
    </div>,
    document.body,
  );
}

function Move(props: { task: string; onClose: () => void }) {
  const lists = useListOptions();
  const { data: task } = useView<TaskDetail>('view.task', { id: props.task });
  const anchor =
    document.querySelector<HTMLElement>(`.content [data-task="${CSS.escape(props.task)}"]`) ??
    document.body;
  if (!task || lists.length === 0) return null;
  return (
    <Options
      anchor={anchor}
      label="Lists"
      options={lists}
      value={task.listId}
      onPick={(list) => void moveToList(task, { id: list.value, name: list.label })}
      onClose={props.onClose}
    />
  );
}

function Name(
  props: ({ make: 'list' | 'folder' } | { make: 'rename'; id: string }) & { onClose: () => void },
) {
  const { data } = useView<Sidebar>('view.sidebar');
  const list =
    props.make === 'rename' ? data?.lists.find((one) => one.id === props.id) : undefined;
  if (props.make === 'rename' && !list) return null;
  return (
    <NameDialog
      title={{ list: 'New list', folder: 'New folder', rename: 'Rename list' }[props.make]}
      action={props.make === 'rename' ? 'Rename' : 'Add'}
      value={list?.name}
      onClose={props.onClose}
      onName={async (name) => {
        if (list) return void edit('list.edit', { id: list.id, name, color: list.color });
        if (props.make === 'folder') return void edit('folder.add', { name, folderId: null });
        const id = await edit<string>('list.add', { name, folderId: null });
        if (id) go({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: id } });
      }}
    />
  );
}
