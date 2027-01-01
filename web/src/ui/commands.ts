// What each of the Mac's commands does here, by the core's id for it
// (core/src/keymap/catalogue.rs). A key, the palette and a menu all run the
// same one. A command with no entry isn't offered or bound.

import { call } from '../client';
import { toDay } from '../format';
import type { Outline, Scope, Sidebar, TaskDetail, Today } from '../types';
import { edit, moveToList, remove, say, toggle, undo } from './actions';
import { download } from './files';
import { show } from './overlays';
import { preference, setPreference } from './preferences';
import { closeTask, go, openTask, parse, type Place, type ScopeView } from './router';

export interface At {
  place: Place;
  /** The task open beside the list: what a command acts on. */
  task: string | null;
  /** The key that ran it, for those that read it. */
  key?: string;
}

interface Command {
  run: (at: At) => unknown;
  /** Acts on the open task, and isn't offered without one. */
  task?: boolean;
  /** Anywhere else it makes sense; everywhere when absent. */
  when?: (at: At) => boolean;
}

/** Where the page is now, read fresh so a key never acts on an older one. */
export function here(key?: string): At {
  const { place, task } = parse(new URL(location.href));
  return { place, task, key };
}

const rows = () => [...document.querySelectorAll<HTMLElement>('.content [data-task]')];
const rowOf = (id: string | null) => rows().find((row) => row.dataset.task === id);

function select(row: HTMLElement | undefined): void {
  if (!row?.dataset.task) return;
  openTask(row.dataset.task);
  row.scrollIntoView({ block: 'nearest' });
}

function step(task: string | null, by: number): void {
  const all = rows();
  const at = all.findIndex((row) => row.dataset.task === task);
  if (at < 0) return select(all[by > 0 ? 0 : all.length - 1]);
  select(all[Math.max(0, Math.min(all.length - 1, at + by))]);
}

const detail = (id: string) => call<TaskDetail>('view.task', { id });

const patch = (values: Record<string, unknown>) => (at: At) =>
  edit('task.edit', { id: at.task, patch: values });

const dueIn = (days: number) => (at: At) => {
  const day = new Date();
  day.setDate(day.getDate() + days);
  return edit('task.edit', { id: at.task, patch: { dueDay: toDay(day) } });
};

/** Puts the keyboard in one of the open task's fields, by the name it has. */
function field(name: string, caret?: 'start' | 'end' | 'all') {
  return () => {
    const wanted = name.toLowerCase();
    const found = [
      ...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLButtonElement>(
        '.details input, .details textarea, .details button',
      ),
    ].find((one) =>
      (one.getAttribute('aria-label') ?? one.labels?.[0]?.textContent ?? '')
        .toLowerCase()
        .startsWith(wanted),
    );
    found?.focus();
    found?.scrollIntoView({ block: 'nearest' });
    if (!found || found instanceof HTMLButtonElement || !caret) return;
    if (caret === 'all') found.select();
    else found.setSelectionRange(...((caret === 'start' ? [0, 0] : [1e6, 1e6]) as [number, number]));
  };
}

const view = (to: ScopeView): Command => ({
  run: ({ place }) => place.at === 'scope' && go({ ...place, view: to }),
  when: ({ place }) => place.at === 'scope' && place.scope.kind !== 'filter',
});

const inList = ({ place }: At) => place.at === 'scope' && place.scope.kind === 'list';
const ordered = (at: At) => inList(at) && at.place.at === 'scope' && at.place.view === 'outline';
const openScope = (scope: Scope) => go({ at: 'scope', view: 'outline', scope });
const inbox = (data: Sidebar) => data.lists.find((list) => list.inbox);

/** The lists in the order the sidebar has them. */
function inOrder(data: Sidebar): Sidebar['lists'] {
  const inside = (folderId: string | null): Sidebar['lists'] => [
    ...data.folders
      .filter((folder) => folder.parentId === folderId)
      .flatMap((folder) => inside(folder.id)),
    ...data.lists.filter((list) => list.folderId === folderId && !list.inbox),
  ];
  return [...data.lists.filter((list) => list.inbox), ...inside(null)];
}

async function beside(id: string | null, by: number) {
  const lists = inOrder(await call<Sidebar>('view.sidebar'));
  const at = lists.findIndex((list) => list.id === id);
  return at < 0 ? lists[by > 0 ? 0 : lists.length - 1] : lists[at + by];
}

const toList = (by: number) => async ({ place }: At) => {
  const current = place.at === 'scope' && place.scope.kind === 'list' ? place.scope.listId : null;
  const next = await beside(current, by);
  if (next) openScope({ kind: 'list', listId: next.id });
};

const carry = (by: number) => async ({ task }: At) => {
  const now = await detail(task!);
  const next = await beside(now.listId, by);
  if (next) await moveToList(now, next);
};

/** Opens a task where it is filed: its list, unfolded as far as it. */
export async function reveal(id: string): Promise<void> {
  const task = await detail(id);
  const above: string[] = [];
  for (let parent = task.parent; parent && above.length < 50; ) {
    above.push(parent.id);
    parent = (await detail(parent.id)).parent;
  }
  const folded = preference<string[]>('folded', []);
  if (folded.some((one) => above.includes(one))) {
    setPreference('folded', folded.filter((one) => !above.includes(one)));
  }
  if (task.status !== 'open') setPreference('showFinished', true);
  openScope({ kind: 'list', listId: task.listId });
  openTask(id);
  for (let tries = 0; tries < 20; tries += 1) {
    await new Promise((done) => setTimeout(done, 100));
    const row = rowOf(id);
    if (row) return row.scrollIntoView({ block: 'center' });
  }
}

async function timer() {
  return (await call<Today>('view.today')).timer;
}

const endBlock = (method: 'focus.done' | 'focus.stop') => async () => {
  const running = await timer();
  if (!running) return say({ text: 'No focus block is running.' });
  await edit(method, { sessionId: running.sessionId, blockId: running.blockId });
};

async function focusOn({ task }: At) {
  const running = await timer();
  if (running?.taskId === task) return endBlock('focus.stop')();
  const begun = await edit<{ queued: boolean }>('focus.start', { id: task });
  if (begun) say({ text: begun.queued ? 'Added to the focus queue' : 'Focus started' });
}

function fold(want: boolean | null) {
  return ({ task }: At) => {
    const button = rowOf(task)?.querySelector<HTMLElement>('.fold[aria-expanded]');
    if (!button) return;
    if (want === null || (button.ariaExpanded === 'true') !== want) button.click();
  };
}

async function foldAll({ place }: At) {
  if (place.at !== 'scope') return;
  const { rows } = await call<Outline>('view.scope', place.scope);
  const ids = rows.filter((row) => row.hasChildren).map((row) => row.id);
  setPreference('folded', [...new Set([...preference<string[]>('folded', []), ...ids])]);
}

async function leave({ place }: At) {
  if (place.at !== 'scope' || place.scope.kind !== 'list' || !place.scope.entered) return;
  const { listId, entered } = place.scope;
  const { parent } = await detail(entered);
  go({ ...place, scope: parent ? { kind: 'list', listId, entered: parent.id } : { kind: 'list', listId } });
  openTask(entered);
}

const aside = (by: number) => ({ task }: At) => {
  const columns = [...document.querySelectorAll<HTMLElement>('.column')];
  const at = columns.findIndex((column) => column.querySelector(`[data-task="${CSS.escape(task ?? '')}"]`));
  const cards = (column?: HTMLElement) => [
    ...(column?.querySelectorAll<HTMLElement>('[data-task]') ?? []),
  ];
  const height = Math.max(0, cards(columns[at]).findIndex((card) => card.dataset.task === task));
  for (let next = at + by; next >= 0 && next < columns.length; next += by) {
    const there = cards(columns[next]);
    if (there.length) return select(there[Math.min(height, there.length - 1)]);
  }
};

/** Vim's `f`: the next key pressed names the row to land on. */
let hunting: { by: number; letter: string } | null = null;
const startsWith = (row: HTMLElement, letter: string) =>
  (row.querySelector('.row-title')?.textContent ?? '').trim().toLowerCase().startsWith(letter);

function hunt(): void {
  if (!hunting) return;
  const { by, letter } = hunting;
  const all = rows();
  const from = all.findIndex((row) => row.dataset.task === here().task);
  for (let at = (from < 0 && by < 0 ? all.length : from) + by; all[at]; at += by) {
    if (startsWith(all[at], letter)) return select(all[at]);
  }
}

const find = (by: number) => () => {
  const pressed = (event: KeyboardEvent) => {
    if (['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
    removeEventListener('keydown', pressed, true);
    event.preventDefault();
    event.stopPropagation();
    if (event.key.length !== 1) return;
    hunting = { by, letter: event.key.toLowerCase() };
    hunt();
  };
  addEventListener('keydown', pressed, true);
};

const settings = (page: string) => () => go({ at: 'settings', page });

export const COMMANDS: Record<string, Command> = {
  goToday: { run: () => go({ at: 'today' }) },
  goPreviousList: { run: toList(-1) },
  goNextList: { run: toList(1) },
  goBack: { run: () => history.back() },
  goForward: { run: () => history.forward() },
  goBoard: view('board'),
  goOutline: view('outline'),
  goMatrix: view('matrix'),
  goEverything: { run: () => openScope({ kind: 'everything' }) },
  goInbox: {
    run: async () => {
      const list = inbox(await call<Sidebar>('view.sidebar'));
      if (list) openScope({ kind: 'list', listId: list.id });
    },
  },
  goFocus: { run: () => go({ at: 'focus' }) },
  goTimeline: { run: () => go({ at: 'review' }) },
  goListNavigator: { run: () => show({ kind: 'palette', lists: true }) },
  goSearch: { run: () => go({ at: 'search' }) },
  goCommandPalette: { run: () => show({ kind: 'palette' }) },
  goKeyboardReference: { run: settings('keys') },
  goSidebarRegion: {
    run: () => {
      setPreference('sidebar', true);
      setTimeout(() => {
        const side = document.querySelector('.sidebar');
        (side?.querySelector<HTMLElement>('[aria-current="page"]') ??
          side?.querySelector<HTMLElement>('button'))?.focus();
      }, 50);
    },
  },
  goTaskRegion: {
    run: ({ task }) => (rowOf(task) ?? rows()[0])?.querySelector<HTMLElement>('.row-open')?.focus(),
  },
  goInspectorRegion: { task: true, run: field('Title') },

  taskNew: {
    run: ({ place }) => {
      const line = document.querySelector<HTMLElement>('.content [data-add]');
      if (line) return line.focus();
      const scope = place.at === 'scope' ? place.scope : null;
      show({ kind: 'add', listId: scope?.kind === 'list' ? scope.listId : undefined });
    },
  },
  taskNewChild: { task: true, run: field('Add a subtask') },
  taskComplete: { task: true, run: async ({ task }) => toggle(await detail(task!)) },
  taskInvalidate: {
    task: true,
    run: async ({ task }) => {
      const { status, title } = await detail(task!);
      const next = status === 'cancelled' ? 'open' : 'cancelled';
      if ((await edit('task.status', { id: task, status: next })) === undefined) return;
      say({
        text: `${next === 'open' ? 'Reinstated' : 'Cancelled'} “${title}”`,
        undo: () => void undo(),
      });
    },
  },
  taskDelete: {
    task: true,
    run: async ({ task }) => {
      if (await remove(await detail(task!))) closeTask();
    },
  },
  taskRename: { task: true, run: field('Title', 'end') },
  taskRenameAppend: { task: true, run: field('Title', 'end') },
  taskRenameInsert: { task: true, run: field('Title', 'start') },
  taskReplace: { task: true, run: field('Title', 'all') },
  taskEditDue: { task: true, run: field('Due') },
  taskEditNotes: { task: true, run: field('Notes', 'end') },
  taskEditTags: { task: true, run: field('Tags', 'end') },
  taskEditRecurrence: { task: true, run: field('Repeat', 'end') },
  taskEditStart: { task: true, run: field('Start') },
  taskEditEstimate: { task: true, run: field('Takes', 'all') },
  taskDueToday: { task: true, run: dueIn(0) },
  taskDueTomorrow: { task: true, run: dueIn(1) },
  taskBury: { task: true, run: (at) => edit('typed.run', { text: 'start tomorrow', task: at.task }) },
  taskClearDue: { task: true, run: patch({ dueDay: null, dueAtMs: null }) },
  taskClearStart: {
    task: true,
    run: (at) => edit('typed.run', { text: 'clear start', task: at.task }),
  },
  taskClearNotes: { task: true, run: patch({ notes: '' }) },
  taskClearTags: { task: true, run: patch({ tags: [] }) },
  taskClearPriority: { task: true, run: patch({ priority: null }) },
  taskSendToBack: { task: true, run: patch({ priority: -1 }) },
  motionSetPriority: { task: true, run: (at) => patch({ priority: Number(at.key) })(at) },
  taskTogglePlannedToday: {
    task: true,
    run: async ({ task }) => {
      const on = !(await detail(task!)).plannedToday;
      if ((await edit('task.plan', { id: task, on })) === undefined) return;
      say({ text: on ? 'Planned for today' : 'Taken off today' });
    },
  },
  taskStartFocus: { task: true, run: focusOn },
  todayStart: { task: true, run: focusOn },
  taskMove: { task: true, run: ({ task }) => show({ kind: 'move', task: task! }) },
  taskOpenLink: {
    task: true,
    run: async ({ task }) => {
      const link = (await detail(task!)).links.find(({ url }) => /^https?:/i.test(url));
      if (link) open(link.url, '_blank', 'noopener');
      else say({ text: 'This task has no link to open.' });
    },
  },
  taskToggleInspector: { task: true, run: closeTask },
  taskGoToList: { task: true, run: ({ task }) => reveal(task!) },
  taskIndent: {
    task: true,
    when: ordered,
    run: ({ task }) => edit('task.indent', { id: task, by: 1 }),
  },
  taskOutdent: {
    task: true,
    when: ordered,
    run: ({ task }) => edit('task.indent', { id: task, by: -1 }),
  },
  taskMoveUp: {
    task: true,
    when: ordered,
    run: ({ task }) => edit('task.shift', { id: task, by: -1 }),
  },
  taskMoveDown: {
    task: true,
    when: ordered,
    run: ({ task }) => edit('task.shift', { id: task, by: 1 }),
  },
  taskMoveToPreviousList: { task: true, run: carry(-1) },
  taskMoveToNextList: { task: true, run: carry(1) },

  focusFinish: { run: endBlock('focus.done') },
  focusStop: { run: endBlock('focus.stop') },

  planEnterTask: {
    task: true,
    run: async ({ task, place }) => {
      const { listId } = await detail(task!);
      const now = place.at === 'scope' ? place.view : 'outline';
      go({ at: 'scope', view: now, scope: { kind: 'list', listId, entered: task! } });
    },
  },
  planLeaveTask: {
    when: ({ place }) =>
      place.at === 'scope' && place.scope.kind === 'list' && Boolean(place.scope.entered),
    run: leave,
  },
  planHideCompleted: {
    when: ({ place }) => place.at === 'scope',
    run: () => setPreference('showFinished', !preference('showFinished', false)),
  },
  planToggleFold: { task: true, when: ordered, run: fold(null) },
  planGrowTask: { task: true, when: ordered, run: fold(true) },
  planShrinkTask: { task: true, when: ordered, run: fold(false) },
  motionOutlineUnfold: { task: true, run: fold(true) },
  motionOutlineFold: { task: true, run: fold(false) },
  planFoldAll: { when: ordered, run: foldAll },
  planUnfoldAll: { when: ordered, run: () => setPreference('folded', []) },

  listNew: { run: () => show({ kind: 'name', make: 'list' }) },
  folderNew: { run: () => show({ kind: 'name', make: 'folder' }) },
  listRename: {
    when: inList,
    run: ({ place }) => {
      if (place.at !== 'scope' || place.scope.kind !== 'list') return;
      show({ kind: 'name', make: 'rename', id: place.scope.listId });
    },
  },
  listArchive: {
    when: inList,
    run: async ({ place }) => {
      if (place.at !== 'scope' || place.scope.kind !== 'list') return;
      const id = place.scope.listId;
      const list = (await call<Sidebar>('view.sidebar')).lists.find((one) => one.id === id);
      if (!list || list.inbox) return say({ text: 'The Inbox can’t be archived.' });
      if ((await edit('list.archive', { id })) === undefined) return;
      go({ at: 'today' });
      say({ text: `Archived ${list.name}`, undo: () => void undo() });
    },
  },

  windowUndo: { run: () => undo() },
  windowRedo: { run: () => undo(true) },
  windowToggleSidebar: { run: () => setPreference('sidebar', !preference('sidebar', true)) },
  windowSyncNow: { run: () => call('sync').then(() => say({ text: 'Synced' })) },
  windowOpenKeymap: { run: settings('keys') },
  windowShowDiagnostics: { run: settings('about') },
  windowExportTheme: {
    run: async () => {
      const { id } = await call<{ id: string }>('view.theme', preference('ownTheme', null) ?? {});
      const file = await edit<{ name: string; text: string }>('view.themeFile', { id });
      if (file) download(file.name, file.text, 'application/json');
    },
  },
  phoneHistory: { run: () => show({ kind: 'history' }) },
  phoneSettings: { run: () => go({ at: 'settings' }) },

  motionSelectNext: { run: ({ task }) => step(task, 1) },
  motionSelectPrevious: { run: ({ task }) => step(task, -1) },
  motionSelectEnds: {
    run: ({ key }) => {
      const all = rows();
      select(['home', 'gg', 'cmd+up'].includes(key ?? '') ? all[0] : all[all.length - 1]);
    },
  },
  motionSelectPage: {
    run: ({ task, key }) => step(task, ['pageup', 'ctrl+u'].includes(key ?? '') ? -8 : 8),
  },
  motionFindForward: { run: find(1) },
  motionFindBackward: { run: find(-1) },
  motionFindRepeat: { run: hunt },
  motionBoardColumn: {
    task: true,
    run: (at) => aside(['left', 'h', 'shift+left'].includes(at.key ?? '') ? -1 : 1)(at),
  },
  motionDismiss: { run: closeTask },
};

export const canRun = (id: string, at: At): boolean => {
  const command = COMMANDS[id];
  return Boolean(command) && (!command.task || at.task !== null) && (command.when?.(at) ?? true);
};

export async function run(id: string, key?: string): Promise<void> {
  const at = here(key);
  if (!canRun(id, at)) return;
  try {
    await COMMANDS[id].run(at);
  } catch (error) {
    say({ text: (error as Error).message, problem: true });
  }
}
