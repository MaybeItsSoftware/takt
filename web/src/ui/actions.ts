// Edits, and what is said about them.

import { useEffect, useState } from 'preact/hooks';
import { call } from '../client';
import { asked } from './asking';
import { celebrate } from './celebrate';
import { preference } from './preferences';
import type { Refusal } from '../shared';
import type { Row } from '../types';
import { deleting, editing } from './turns';

export interface Notice {
  text: string;
  /** Puts back what was just done. */
  undo?: () => void;
  problem?: boolean;
}

let notice: Notice | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
/** Rows just finished, which stay drawn a moment so a slip can be seen. */
const lingering = new Set<string>();
const watchers = new Set<() => void>();
const changed = () => watchers.forEach((watcher) => watcher());

const LINGER = 3000;

export function say(next: Notice | null): void {
  notice = next;
  clearTimeout(timer);
  if (next) timer = setTimeout(() => say(null), next.undo || next.problem ? 7000 : 4000);
  changed();
}

function useChanges(): void {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
}

export function useNotice(): Notice | null {
  useChanges();
  return notice;
}

export function useLingering(): ReadonlySet<string> {
  useChanges();
  return lingering;
}

/** Runs an edit, saying why when it is refused. Nothing when it was. A dialog
 * covers the usual place for saying so, and passes its own. */
export async function edit<T>(
  method: string,
  args: unknown = null,
  refused = (text: string) => say({ text, problem: true }),
): Promise<T | undefined> {
  try {
    return await call<T>(method, args);
  } catch (error) {
    refused((error as Refusal).message);
    return undefined;
  }
}

/** Undoes the last step, whoever's it was in this browser. */
export async function undo(redo = false): Promise<void> {
  const label = await edit<string | null>(redo ? 'redo' : 'undo');
  if (label === undefined) return;
  lingering.clear();
  say({
    text: label ? `${redo ? 'Redid' : 'Undid'} ${label}` : `Nothing to ${redo ? 'redo' : 'undo'}`,
  });
}

export async function toggle(task: Pick<Row, 'id' | 'title'>): Promise<void> {
  const before = lingering.has(task.id);
  if (!before) lingering.add(task.id);
  const result = await edit<{ done: boolean; daily: boolean; timed?: boolean }>('task.toggle', {
    id: task.id,
  });
  if (!result?.done) {
    lingering.delete(task.id);
    changed();
    return;
  }
  celebrate(task.id);
  setTimeout(() => {
    lingering.delete(task.id);
    changed();
  }, LINGER);
  say({
    text: result.daily ? `Ticked “${task.title}” for today` : `Completed “${task.title}”`,
    undo: () => {
      lingering.delete(task.id);
      // A day's tick is taken back as one, since it isn't always the last step.
      // A timed block is one step to undo, its logged time with it.
      void (result.daily && !result.timed ? edit('task.toggle', { id: task.id }) : undo());
    },
  });
}

/** Cancelled is finished without being done; it stays where it was. */
export async function setStatus(
  task: Pick<Row, 'id' | 'title'>,
  status: 'open' | 'cancelled',
): Promise<void> {
  if ((await edit('task.status', { id: task.id, status })) === undefined) return;
  say({
    text: `${status === 'open' ? 'Reinstated' : 'Cancelled'} “${task.title}”`,
    undo: () => void undo(),
  });
}

/** Changes a task's fields, asking first where one turn of a repeat and the
 * rest of them could be meant. */
export async function change(
  task: Pick<Row, 'id' | 'title' | 'repeats'>,
  patch: Record<string, unknown>,
): Promise<boolean> {
  const turn = task.repeats ? await editing(task, patch) : {};
  if (!turn) return false;
  const method = task.repeats ? 'turn.edit' : 'task.edit';
  return (await edit(method, { id: task.id, patch, ...turn })) !== undefined;
}

export async function remove(
  task: Pick<Row, 'id' | 'title'> & Partial<Pick<Row, 'repeats' | 'daily'>>,
): Promise<boolean> {
  if (task.repeats || task.daily) {
    const choice = await deleting(task);
    if (choice === null) return false;
    if (choice !== 'delete') {
      if ((await edit(`turn.${choice}`, { id: task.id })) === undefined) return false;
      const what = choice === 'skip' ? 'Skipped' : 'Stopped repeating';
      say({ text: `${what} “${task.title}”`, undo: () => void undo() });
      return choice === 'skip' && !task.daily;
    }
  } else if (
    preference('askToDelete', false) &&
    !(await asked({
      title: `Delete “${task.title}”?`,
      text: 'Everything beneath it goes too. Undo brings it back.',
      confirm: 'Delete',
    }))
  ) {
    return false;
  }
  if ((await edit('task.delete', { id: task.id })) === undefined) return false;
  say({ text: `Deleted “${task.title}”`, undo: () => void undo() });
  return true;
}

export async function moveToList(
  task: Pick<Row, 'id' | 'title'>,
  list: { id: string; name: string },
): Promise<void> {
  if ((await edit('task.move', { id: task.id, listId: list.id })) === undefined) return;
  say({ text: `Moved “${task.title}” to ${list.name}`, undo: () => void undo() });
}
