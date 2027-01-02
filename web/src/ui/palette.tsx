// One box for everything: commands, typed commands, lists and tasks. Over the
// page for ⌘K, and as the Search screen.

import { CornerDownLeft, Filter, Layers, Search } from 'lucide-preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import type { Row, Scope } from '../types';
import { edit, say, undo } from './actions';
import { canRun, COMMANDS, here, run } from './commands';
import { keysOf, keyText, useKeymap, usesKeys, type Bound } from './keyboard';
import { Dot, Switch } from './parts';
import { keptKeymap } from './keyboard';
import { preference, setPreference, usePreference } from './preferences';
import { go, openTask, useRoute } from './router';
import { TaskRow } from './row';

interface Found {
  kind: 'everything' | 'filter' | 'list' | 'nested';
  id: string;
  listId?: string;
  name: string;
  detail: string;
  color?: string | null;
}

interface Answer {
  commands: Bound[];
  places: Found[];
  typed: { label: string; needsTask: boolean } | { problem: string } | null;
}

interface Hit extends Row {
  snippet: string | null;
}

interface Choice {
  id: string;
  group: string;
  draw: () => preact.JSX.Element;
  pick: () => void;
}

const scopeOf = (place: Found): Scope =>
  place.kind === 'everything'
    ? { kind: 'everything' }
    : place.kind === 'filter'
      ? { kind: 'filter', id: place.id }
      : place.kind === 'nested'
        ? { kind: 'list', listId: place.listId!, entered: place.id }
        : { kind: 'list', listId: place.id };

async function runTyped(text: string): Promise<void> {
  const did = await edit<{ did?: string; list?: string }>('typed.run', { text, task: here().task });
  if (did?.list) go({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: did.list } });
  else if (did) say({ text: did.did!, undo: () => void undo() });
}

export function Find(props: {
  /** Only places to go, for finding a list. */
  lists?: boolean;
  /** As a screen of its own, its tasks drawn as they are everywhere else. */
  page?: boolean;
  onDone: () => void;
}) {
  const { place, task } = useRoute();
  const [query, setQuery] = useState('');
  const [at, setAt] = useState(0);
  const [finished, setFinished] = usePreference('searchFinished', false);
  const keys = useKeymap();
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), []);
  useEffect(() => setAt(0), [query]);
  const now = { place, task };
  const { data } = useView<Answer>('view.palette', {
    query,
    commands: props.lists ? [] : Object.keys(COMMANDS).filter((one) => canRun(one, now)),
    recents: preference<string[]>('recentCommands', []),
    keymap: keptKeymap(),
  });
  const { data: hits } = useView<Hit[]>('view.find', { query: props.lists ? '' : query, finished });
  // The last answer stays while the next is asked for, so nothing flickers.
  const kept = useRef<{ data: Answer | null; hits: Hit[] }>({ data: null, hits: [] });
  if (data) kept.current.data = data;
  if (hits) kept.current.hits = hits;
  const answer = kept.current.data;
  const tasks = query.trim() ? kept.current.hits : [];

  const choices: Choice[] = [];
  const typed = answer?.typed;
  if (!props.lists && typed && 'label' in typed && (!typed.needsTask || task)) {
    choices.push({
      id: 'typed',
      group: 'Command',
      draw: () => (
        <>
          <CornerDownLeft size={16} aria-hidden="true" />
          <span>{typed.label}</span>
        </>
      ),
      pick: () => void runTyped(query),
    });
  }
  const commands = (): Choice[] =>
    (answer?.commands ?? [])
      .filter((one) => !one.motion)
      .map((one) => ({
        id: one.id,
        group: 'Commands',
        draw: () => <CommandRow command={keys?.commands.find((c) => c.id === one.id) ?? one} />,
        pick: () => {
          const recents = preference<string[]>('recentCommands', []);
          setPreference('recentCommands', [
            one.id,
            ...recents.filter((other) => other !== one.id),
          ].slice(0, 20));
          void run(one.id);
        },
      }));
  const places = (): Choice[] =>
    (answer?.places ?? []).map((one) => ({
      id: `${one.kind}.${one.id}`,
      group: 'Lists',
      draw: () => (
        <>
          <span class="side-mark" aria-hidden="true">
            {one.kind === 'everything' ? (
              <Layers size={16} />
            ) : one.kind === 'filter' ? (
              <Filter size={16} />
            ) : (
              <Dot color={one.color} />
            )}
          </span>
          <span>{one.name}</span>
          {one.detail ? <span class="choice-detail">{one.detail}</span> : null}
        </>
      ),
      pick: () => go({ at: 'scope', view: 'outline', scope: scopeOf(one) }),
    }));
  // A list called what was typed is meant more often than a command with its
  // letters somewhere in it.
  const start = query.trim().toLowerCase();
  const named =
    start !== '' && (answer?.places ?? []).some((one) => one.name.toLowerCase().startsWith(start));
  if (props.page || named) choices.push(...places(), ...commands());
  else choices.push(...commands(), ...places());
  if (!props.page) {
    choices.push(
      ...tasks.slice(0, 20).map((one) => ({
        id: `task.${one.id}`,
        group: 'Tasks',
        draw: () => (
          <>
            <span class={one.status === 'open' ? undefined : 'finished'}>{one.title}</span>
            <span class="choice-detail">{one.listName}</span>
          </>
        ),
        pick: () => openTask(one.id),
      })),
    );
  }
  const chosen = Math.min(at, choices.length - 1);
  const move = (by: number) => {
    if (choices.length === 0) return;
    const next = (chosen + by + choices.length) % choices.length;
    setAt(next);
    list.current?.querySelector(`[data-at="${next}"]`)?.scrollIntoView({ block: 'nearest' });
  };
  const pick = (choice: Choice | undefined) => {
    if (!choice) return;
    props.onDone();
    choice.pick();
  };
  const problem = typed && 'problem' in typed ? typed.problem : null;
  const needs = typed && 'needsTask' in typed && typed.needsTask && !task;
  const empty =
    Boolean(query.trim()) && answer !== null && choices.length === 0 && tasks.length === 0;
  return (
    <div class={props.page ? 'page find-page' : 'find'}>
      <label class="find-box">
        <Search size={16} aria-hidden="true" />
        <input
          ref={input}
          data-first
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls={id}
          aria-activedescendant={chosen >= 0 ? `${id}-${chosen}` : undefined}
          aria-label={props.page ? 'Search tasks and notes' : 'Find'}
          placeholder={
            props.lists ? 'Go to a list' : props.page ? 'Search everything' : 'Find, or type a command'
          }
          value={query}
          onInput={(event) => setQuery(event.currentTarget.value)}
          onKeyDown={(event) => {
            const by = { ArrowDown: 1, ArrowUp: -1 }[event.key];
            if (by) {
              event.preventDefault();
              move(by);
            } else if (event.key === 'Enter') {
              event.preventDefault();
              // On the screen the tasks found come first.
              if (props.page && at === 0 && tasks[0]) openTask(tasks[0].id);
              else if (!props.page || query.trim()) pick(choices[chosen]);
            }
          }}
        />
      </label>
      {problem ? <p class="find-said problem">{problem}</p> : null}
      {needs ? <p class="find-said">Open a task first to change it from here.</p> : null}
      {empty ? <p class="empty">Nothing matches.</p> : null}
      {props.page && query.trim() ? (
        <>
          <div class="rows">
            {tasks.map((row) => (
              <TaskRow key={row.id} row={row} list selected={row.id === task} lead={row.snippet} />
            ))}
          </div>
        </>
      ) : null}
      <div ref={list} id={id} role="listbox" aria-label="Results" class="find-list">
        {choices.map((choice, index) => (
          <div key={choice.id} role="presentation">
            {choice.group !== choices[index - 1]?.group ? <h3>{choice.group}</h3> : null}
            <button
              type="button"
              role="option"
              tabIndex={-1}
              id={`${id}-${index}`}
              data-at={index}
              aria-selected={index === chosen}
              class="choice"
              onClick={() => pick(choice)}
            >
              {choice.draw()}
            </button>
          </div>
        ))}
      </div>
      {props.page ? (
        <div class="find-options">
          <Switch label="Include finished tasks" on={finished} onChange={setFinished} />
        </div>
      ) : null}
    </div>
  );
}

function CommandRow(props: { command: Bound }) {
  const key = usesKeys() ? keysOf(props.command)[0] : undefined;
  return (
    <>
      <span>{props.command.title}</span>
      {key ? <kbd>{keyText(key)}</kbd> : null}
    </>
  );
}

export function SearchView() {
  return <Find page onDone={() => undefined} />;
}
