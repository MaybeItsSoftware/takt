// The frame: the lists, what is open, and the details of a task.

import { PanelLeft, Redo2, Undo2, X } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { call, useStatus, useView } from '../client';
import { longDay } from '../format';
import type { Row, Scope, Sidebar as Lists } from '../types';
import { toggle, undo, useNotice, say } from './actions';
import { BoardView } from './board';
import { Details } from './details';
import { ScopeMenu } from './listmenus';
import { FocusView, FocusWatch } from './focus';
import { MatrixView } from './matrix';
import { OutlineView } from './outline';
import { Panes } from './panes';
import { IconButton, Segments, usePhone } from './parts';
import { usePreference } from './preferences';
import { Questions } from './questions';
import { ReviewView } from './review';
import { closeTask, go, openTask, useRoute, type Place } from './router';
import { TaskRow } from './row';
import { SettingsView } from './settings';
import { Sidebar } from './sidebar';
import { finishSignIn, NewPassword, SignIn } from './signin';
import { TodayView } from './today';

export function App() {
  const { status, outdated } = useStatus();
  const [problem, setProblem] = useState<string | null>(null);
  const [finishing, setFinishing] = useState(() => /[?&#](code|error_description)=/.test(location.href));
  useEffect(() => {
    void finishSignIn().then((said) => {
      setProblem(said);
      setFinishing(false);
    });
  }, []);

  if (outdated) {
    return (
      <Notice
        title="Takt was updated"
        text="A newer version is open in another tab."
        action="Reload"
        onAction={() => location.reload()}
      />
    );
  }
  if (status.choosePassword) return <NewPassword />;
  if (finishing || status.phase === 'opening') return null;
  if (status.phase === 'signedOut' || status.phase === 'sessionEnded') {
    return <SignIn status={status} problem={problem} />;
  }
  if (!status.ready) return <FirstSync />;
  return <Workspace />;
}

/** The account's tasks arriving for the first time. Said only if it takes
 * long enough to wonder. */
function FirstSync() {
  const { status } = useStatus();
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setSlow(true), 600);
    return () => clearTimeout(timer);
  }, []);
  if (status.phase === 'syncing' || status.phase === 'idle') {
    return slow ? <Notice title="Getting your tasks" /> : null;
  }
  return (
    <Notice
      title={
        status.phase === 'needsSubscription' ? 'Takt Sync is needed' : 'Your tasks haven’t arrived'
      }
      text={status.problem ?? undefined}
      action="Reload"
      onAction={() => location.reload()}
      other
    />
  );
}

function Notice(props: {
  title: string;
  text?: string;
  action?: string;
  onAction?: () => void;
  other?: boolean;
}) {
  return (
    <main class="sign-in">
      <div role="status">
        <h1>{props.title}</h1>
        {props.text ? <p>{props.text}</p> : null}
        {props.action ? (
          <button type="button" class="button primary" onClick={props.onAction}>
            {props.action}
          </button>
        ) : null}
        {props.other ? <SignOutButton /> : null}
      </div>
    </main>
  );
}

function SignOutButton() {
  return (
    <button
      type="button"
      class="button"
      onClick={() => void call('auth.signOut', { losing: true })}
    >
      Sign out
    </button>
  );
}

export function Problem(props: { text: string }) {
  return <p class="empty">{props.text}</p>;
}

function useTitle(place: Place): string {
  const { data } = useView<Lists>('view.sidebar');
  if (place.at === 'today') return 'Today';
  if (place.at === 'search') return 'Search';
  if (place.at === 'focus') return 'Focus';
  if (place.at === 'review') return 'Review';
  if (place.at === 'settings') return 'Settings';
  const { scope } = place;
  if (scope.kind === 'everything') return 'Everything';
  const named =
    scope.kind === 'filter'
      ? data?.filters.find((filter) => filter.id === scope.id)
      : scope.entered
        ? data?.nested.find((item) => item.id === scope.entered)
        : data?.lists.find((list) => list.id === scope.listId);
  return named?.name ?? '';
}

function Workspace() {
  const { place, task } = useRoute();
  const { status } = useStatus();
  const phone = usePhone();
  const [drawer, setDrawer] = useState(false);
  const [sidebar, setSidebar] = usePreference('sidebar', true);
  const [showFinished, setShowFinished] = usePreference('showFinished', false);
  const { data: lists } = useView<Lists>('view.sidebar');
  const title = useTitle(place);
  useKeys(task);
  const scope: Scope | null = place.at === 'scope' ? place.scope : null;
  const side = (
    <Sidebar place={place} status={status} onGo={() => setDrawer(false)} />
  );
  const views =
    place.at === 'scope' && place.scope.kind !== 'filter' ? (
      <Segments
        label="View"
        value={place.view}
        options={[
          { value: 'outline', label: 'Outline' },
          { value: 'board', label: 'Board' },
          { value: 'matrix', label: 'Matrix' },
        ]}
        onChange={(view) => go({ ...place, view })}
      />
    ) : null;
  return (
    <div class={`frame ${!phone && sidebar ? 'with-sidebar' : ''} ${task ? 'with-details' : ''}`}>
      {phone ? <Drawer open={drawer} onClose={() => setDrawer(false)}>{side}</Drawer> : sidebar ? side : null}
      <main class="main" inert={phone && task !== null}>
        <header class="bar">
          <IconButton
            icon={PanelLeft}
            label="Lists"
            expanded={phone ? drawer : sidebar}
            onClick={() => (phone ? setDrawer(true) : setSidebar(!sidebar))}
          />
          <h1>{title}</h1>
          {place.at === 'today' && !phone ? (
            <span class="bar-date">{longDay(new Date())}</span>
          ) : null}
          <span class="bar-space" />
          {phone ? null : views}
          <ScopeMenu place={place} />
          <IconButton
            icon={Undo2}
            label={lists?.undo ? `Undo ${lists.undo}` : 'Undo'}
            disabled={!lists?.undo}
            onClick={() => void undo()}
          />
          {phone ? null : (
            <IconButton
              icon={Redo2}
              label={lists?.redo ? `Redo ${lists.redo}` : 'Redo'}
              disabled={!lists?.redo}
              onClick={() => void undo(true)}
            />
          )}
        </header>
        {phone && views ? <div class="views">{views}</div> : null}
        <div class="content" key={JSON.stringify(place)}>
          {place.at === 'today' ? <TodayView selected={task} /> : null}
          {place.at === 'focus' ? <FocusView selected={task} /> : null}
          {place.at === 'review' ? <ReviewView selected={task} /> : null}
          {place.at === 'settings' ? <SettingsView page={place.page} /> : null}
          {place.at === 'search' ? <SearchView selected={task} /> : null}
          {scope && place.at === 'scope' ? (
            <>
              {place.view === 'board' ? (
                <BoardView scope={scope} selected={task} showFinished={showFinished} />
              ) : place.view === 'matrix' ? (
                <MatrixView scope={scope} selected={task} showFinished={showFinished} />
              ) : (
                <OutlineView scope={scope} selected={task} showFinished={showFinished} />
              )}
              <div class="foot">
                <button
                  type="button"
                  class="button small"
                  aria-pressed={showFinished}
                  onClick={() => setShowFinished(!showFinished)}
                >
                  {showFinished ? 'Hide finished' : 'Show finished'}
                </button>
              </div>
            </>
          ) : null}
        </div>
        <Said />
      </main>
      {task ? <Details id={task} /> : null}
      <Questions />
      <Panes />
      <FocusWatch title={title} />
    </div>
  );
}

function Drawer(props: { open: boolean; onClose: () => void; children: ComponentChildren }) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (props.open) box.current?.showModal();
    else box.current?.close();
  }, [props.open]);
  return (
    <dialog
      ref={box}
      class="drawer"
      aria-label="Lists"
      onClose={props.onClose}
      onClick={(event) => event.target === box.current && props.onClose()}
    >
      {props.children}
    </dialog>
  );
}

/** What was just done, and the way back from it. */
function Said() {
  const notice = useNotice();
  return (
    <div class="said-place" aria-live="polite">
      {notice ? (
        <div class={`notice ${notice.problem ? 'problem' : ''}`}>
          <span>{notice.text}</span>
          {notice.undo ? (
            <button
              type="button"
              class="button small"
              onClick={() => {
                say(null);
                notice.undo?.();
              }}
            >
              Undo
            </button>
          ) : null}
          <IconButton icon={X} label="Dismiss" onClick={() => say(null)} />
        </div>
      ) : null}
    </div>
  );
}

function SearchView(props: { selected: string | null }) {
  const [query, setQuery] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const { data } = useView<Row[]>('view.search', { query });
  useEffect(() => input.current?.focus(), []);
  return (
    <div class="page">
      <input
        ref={input}
        type="text"
        class="field search-box"
        aria-label="Search tasks and notes"
        placeholder="Search tasks and notes"
        value={query}
        onInput={(event) => setQuery(event.currentTarget.value)}
      />
      {query.trim() && data?.length === 0 ? <p class="empty">Nothing matches.</p> : null}
      <div class="rows">
        {(data ?? []).map((row) => (
          <TaskRow key={row.id} row={row} list selected={row.id === props.selected} />
        ))}
      </div>
    </div>
  );
}

/** The Mac's plainest keys, where nothing is being typed. */
function useKeys(task: string | null): void {
  useEffect(() => {
    const pressed = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if (target.closest('input, textarea, dialog, [role="dialog"]')) return;
      const command = event.metaKey || event.ctrlKey;
      if (command && event.key.toLowerCase() === 'z') {
        event.preventDefault();
        void undo(event.shiftKey);
        return;
      }
      if (command || event.altKey) return;
      const rows = [...document.querySelectorAll<HTMLElement>('.content [data-task]')];
      const step = { j: 1, ArrowDown: 1, k: -1, ArrowUp: -1 }[event.key];
      if (step) {
        event.preventDefault();
        const at = rows.findIndex((row) => row.dataset.task === task);
        const next =
          at < 0 ? rows[step > 0 ? 0 : rows.length - 1] : rows[at + step];
        if (next?.dataset.task) {
          openTask(next.dataset.task);
          next.scrollIntoView({ block: 'nearest' });
        }
      } else if (event.key === 'x' && task) {
        const row = rows.find((one) => one.dataset.task === task);
        void toggle({ id: task, title: row?.querySelector('.row-title, .running-title')?.textContent ?? '' });
      } else if (event.key === 'n') {
        event.preventDefault();
        document.querySelector<HTMLElement>('[data-add]')?.focus();
      } else if (event.key === '/') {
        event.preventDefault();
        go({ at: 'search' });
      } else if (event.key === 'Escape') {
        closeTask();
      }
    };
    addEventListener('keydown', pressed);
    return () => removeEventListener('keydown', pressed);
  }, [task]);
}
