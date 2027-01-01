// The fields most tasks leave empty: each is a line in the pane only once it
// is set, or asked for from the Add menu.

import { Plus, Search, X } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { dayName, length, time } from '../format';
import { safeLink } from '../links';
import type { Linked, PlaceRow, Row, TaskDetail } from '../types';
import { edit, say } from './actions';
import { at, DayButton, TimeField } from './days';
import { Dropdown, GrowingText, IconButton, Popover, TextField } from './parts';
import { openTask } from './router';

/** A labelled stack of things, each opened by its name and taken off. */
function Items(props: { label: string; children: ComponentChildren }) {
  return (
    <div class="line tall">
      <span>{props.label}</span>
      <div class="stack">{props.children}</div>
    </div>
  );
}

function TaskItem(props: { task: Linked; onRemove?: () => void }) {
  const { task } = props;
  return (
    <div class="item">
      <button
        type="button"
        class={`button choose ${task.done ? 'finished' : ''}`}
        onClick={() => openTask(task.id)}
      >
        <span>{task.title}</span>
      </button>
      {props.onRemove ? (
        <IconButton icon={X} label={`Remove ${task.title}`} onClick={props.onRemove} />
      ) : null}
    </div>
  );
}

export function BlockedBy(props: { task: TaskDetail }) {
  const { task } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <Items label="Blocked by">
      {task.waitsFor.map((other) => (
        <TaskItem
          key={other.id}
          task={other}
          onRemove={() => void edit('blocker.remove', { id: task.id, blockerId: other.id })}
        />
      ))}
      <button
        type="button"
        class="button choose"
        aria-haspopup="dialog"
        aria-expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        <Plus size={16} aria-hidden="true" />
        <span>Add a task</span>
      </button>
      {anchor ? (
        <TaskPicker
          anchor={anchor}
          without={[task.id, ...task.waitsFor.map((other) => other.id)]}
          onPick={(id) => void edit('blocker.add', { id: task.id, blockerId: id })}
          onMake={(title) => void edit('blocker.make', { id: task.id, title })}
          onClose={() => setAnchor(null)}
        />
      ) : null}
    </Items>
  );
}

export function Blocks(props: { task: TaskDetail }) {
  return (
    <Items label="Holds up">
      {props.task.blocks.map((other) => (
        <TaskItem key={other.id} task={other} />
      ))}
    </Items>
  );
}

/** An open task found by typing, or one made with what was typed. */
function TaskPicker(props: {
  anchor: HTMLElement;
  without: string[];
  onPick: (id: string) => void;
  onMake: (title: string) => void;
  onClose: () => void;
}) {
  const [typed, setTyped] = useState('');
  const { data } = useView<Row[]>('view.search', { query: typed });
  const found = (data ?? [])
    .filter((row) => row.status === 'open' && !props.without.includes(row.id))
    .slice(0, 8);
  const done = (then: () => void) => {
    props.onClose();
    props.anchor.focus();
    then();
  };
  return (
    <Popover anchor={props.anchor} label="Blocked by" onClose={props.onClose}>
      <div class="task-picker">
        <label class="choice-search">
          <Search size={16} aria-hidden="true" />
          <input
            data-first
            type="text"
            placeholder="Find a task, or name a new one"
            aria-label="Find a task, or name a new one"
            value={typed}
            onInput={(event) => setTyped(event.currentTarget.value)}
          />
        </label>
        <div class="choices">
          {found.map((row) => (
            <button
              key={row.id}
              type="button"
              class="choice"
              onClick={() => done(() => props.onPick(row.id))}
            >
              <span>{row.title}</span>
              <small>{row.listName}</small>
            </button>
          ))}
          {typed.trim() ? (
            <button
              type="button"
              class="choice"
              onClick={() => done(() => props.onMake(typed.trim()))}
            >
              <Plus size={16} aria-hidden="true" />
              <span>Make “{typed.trim()}” first</span>
            </button>
          ) : null}
        </div>
      </div>
    </Popover>
  );
}

const CHASES = [
  [null, 'Once'],
  [1, 'Every day'],
  [2, 'Every 2 days'],
  [3, 'Every 3 days'],
  [7, 'Every week'],
  [14, 'Every 2 weeks'],
  [30, 'Every 30 days'],
] as const;

export function WaitingOn(props: { task: TaskDetail }) {
  const { task } = props;
  const save = (change: { on?: string | null; followUpAtMs?: number | null; everyDays?: number | null }) =>
    void edit('waiting.set', {
      id: task.id,
      on: task.waitingOn,
      followUpAtMs: task.followUpAtMs,
      everyDays: task.followUpEveryDays,
      ...change,
    });
  const chase = task.followUpAtMs === null ? null : new Date(task.followUpAtMs);
  const every = task.followUpEveryDays;
  return (
    <>
      <TextField
        label="Waiting on"
        placeholder="Who or what"
        value={task.waitingOn ?? ''}
        onSave={(text) =>
          save(
            text.trim() ? { on: text.trim() } : { on: null, followUpAtMs: null, everyDays: null },
          )
        }
      />
      {task.waitingOn ? (
        <>
          <div class="line">
            <span>Chase</span>
            <span class="together">
              <DayButton
                label="Chase on"
                day={chase}
                onPick={(day) =>
                  save({ followUpAtMs: at(day, chase?.getHours() ?? 9, chase?.getMinutes() ?? 0) })
                }
              />
              {chase ? (
                <IconButton
                  icon={X}
                  label="Don’t chase"
                  onClick={() => save({ followUpAtMs: null, everyDays: null })}
                />
              ) : null}
            </span>
          </div>
          {chase ? (
            <>
              <TimeField value={chase} onSave={(ms) => save({ followUpAtMs: ms })} />
              <div class="line">
                <span>Chase again</span>
                <Dropdown
                  label="Chase again"
                  value={String(every)}
                  options={[
                    ...CHASES.map(([days, label]) => ({ value: String(days), label })),
                    ...(CHASES.some(([days]) => days === every)
                      ? []
                      : [{ value: String(every), label: `Every ${every} days` }]),
                  ]}
                  onChange={(value) => save({ everyDays: value === 'null' ? null : Number(value) })}
                />
              </div>
            </>
          ) : null}
        </>
      ) : null}
    </>
  );
}

export function Links(props: { task: TaskDetail }) {
  const { task } = props;
  const [typed, setTyped] = useState('');
  const add = async () => {
    if (!typed.trim()) return;
    if ((await edit('link.add', { id: task.id, url: typed.trim() })) !== undefined) setTyped('');
  };
  return (
    <Items label="Links">
      {task.links.map((link) => {
        const href = safeLink(link.url);
        return (
          <div key={link.url} class="item">
            {href ? (
              <a class="button choose" href={href} target="_blank" rel="noopener noreferrer">
                <span>{link.title}</span>
              </a>
            ) : (
              <span class="choose">{link.title}</span>
            )}
            <IconButton
              icon={X}
              label={`Remove ${link.title}`}
              onClick={() => void edit('link.remove', { id: task.id, url: link.url })}
            />
          </div>
        );
      })}
      <form
        class="item"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <input
          type="text"
          inputMode="url"
          class="field"
          aria-label="Add a link"
          placeholder="Paste a link"
          value={typed}
          onInput={(event) => setTyped(event.currentTarget.value)}
        />
        {typed.trim() ? (
          <button type="submit" class="button">
            Add
          </button>
        ) : null}
      </form>
    </Items>
  );
}

export const QUADRANTS = ['Do now', 'Schedule', 'Delegate', 'Eliminate'];

export function MatrixPlace(props: { task: TaskDetail }) {
  const { task } = props;
  return (
    <div class="line">
      <span>Matrix</span>
      <Dropdown
        label="Matrix"
        value={String(task.quadrant)}
        options={[
          { value: 'null', label: 'Not placed' },
          ...QUADRANTS.map((label, index) => ({ value: String(index), label })),
        ]}
        onChange={(value) =>
          void edit('matrix.set', { id: task.id, quadrant: value === 'null' ? null : Number(value) })
        }
      />
    </div>
  );
}

export function BoardColumn(props: { task: TaskDetail }) {
  const { board, id } = props.task;
  const filed = board.column ?? board.columns[0]?.id ?? '';
  return (
    <div class="line">
      <span>Column</span>
      <Dropdown
        label="Column"
        value={filed}
        options={board.columns.map((column) => ({ value: column.id, label: column.title }))}
        onChange={(columnId) => void edit('task.toColumn', { id, key: board.key, columnId })}
      />
    </div>
  );
}

export function AssignedTo(props: { task: TaskDetail }) {
  const { sharing, id } = props.task;
  if (!sharing) return null;
  const name = (member: { name: string; you: boolean }) => (member.you ? 'You' : member.name);
  const held = sharing.assignee;
  const members = sharing.members.some((member) => member.id === held?.id) || !held
    ? sharing.members
    : [...sharing.members, held];
  return (
    <div class="line">
      <span>Assigned to</span>
      <Dropdown
        label="Assigned to"
        value={held?.id ?? ''}
        options={[
          { value: '', label: 'Anyone' },
          ...members.map((member) => ({ value: member.id, label: name(member) })),
        ]}
        onChange={(value) => void edit('assign.set', { id, accountId: value || null })}
      />
    </div>
  );
}

export function PlacesOf(props: { task: TaskDetail }) {
  const { task } = props;
  const { data } = useView<PlaceRow[]>('view.places');
  const [typed, setTyped] = useState('');
  const others = (data ?? []).filter((place) => !task.places.some((one) => one.id === place.id));
  return (
    <Items label="Places">
      {task.places.map((place) => (
        <div key={place.id} class="item">
          <span class="choose">{place.name}</span>
          <IconButton
            icon={X}
            label={`Remove ${place.name}`}
            onClick={() => void edit('place.tie', { id: task.id, placeId: place.id, on: false })}
          />
        </div>
      ))}
      {others.length > 0 ? (
        <Dropdown
          label="Add a place"
          value=""
          options={[
            { value: '', label: 'Choose a place' },
            ...others.map((place) => ({ value: place.id, label: place.name })),
          ]}
          onChange={(placeId) =>
            placeId && void edit('place.tie', { id: task.id, placeId, on: true })
          }
        />
      ) : null}
      <form
        class="item"
        onSubmit={async (event) => {
          event.preventDefault();
          if (!typed.trim()) return;
          const made = await edit('place.add', { text: typed.trim(), taskId: task.id });
          if (made !== undefined) setTyped('');
        }}
      >
        <input
          type="text"
          class="field"
          aria-label="New place"
          placeholder="New place"
          value={typed}
          onInput={(event) => setTyped(event.currentTarget.value)}
        />
        {typed.trim() ? (
          <button type="submit" class="button">
            Add
          </button>
        ) : null}
      </form>
    </Items>
  );
}

export function AgentContext(props: { task: TaskDetail }) {
  const { task } = props;
  const list = task.listName ?? 'the list';
  const save = async (method: string, id: string, text: string) => {
    if ((await edit(method, { id, text })) !== undefined) say({ text: 'Agent context saved' });
  };
  return (
    <section>
      <h2>Agent context</h2>
      <GrowingText
        class="field"
        label="Agent context for this task"
        placeholder="For this task"
        value={task.agentContext}
        onSave={(text) => void save('context.task', task.id, text)}
      />
      <GrowingText
        class="field"
        label={`Agent context for everything in ${list}`}
        placeholder={`For everything in ${list}`}
        value={task.listContext}
        onSave={(text) => void save('context.list', task.listId, text)}
      />
    </section>
  );
}

const moment = (ms: number) => `${dayName(new Date(ms))} ${time(new Date(ms))}`;

/** The time logged on a task, and where the task came from. */
export function Past(props: { task: TaskDetail }) {
  const { task } = props;
  const [open, setOpen] = useState(false);
  const id = useId();
  const by = (member: { name: string } | null | undefined) => (member ? ` by ${member.name}` : '');
  return (
    <section class="past">
      {task.work.length > 0 ? (
        <>
          <button
            type="button"
            class="button past-work"
            aria-expanded={open}
            aria-controls={id}
            onClick={() => setOpen(!open)}
          >
            <span>Worked {length(task.loggedSeconds)}</span>
            <span>{open ? 'Hide' : 'Show'}</span>
          </button>
          {open ? (
            <ul id={id}>
              {task.work.map((block) => (
                <li key={block.id}>
                  <span>{moment(block.atMs)}</span>
                  <span class="mono">{length(block.seconds)}</span>
                </li>
              ))}
            </ul>
          ) : null}
        </>
      ) : null}
      <p>
        Added {moment(task.createdAtMs)}
        {by(task.sharing?.createdBy)}
      </p>
      {task.completedAtMs !== null ? (
        <p>
          Finished {moment(task.completedAtMs)}
          {by(task.sharing?.completedBy)}
        </p>
      ) : null}
    </section>
  );
}

/** Puts the caret in a field that was just asked for. */
export function useArrival(field: string | null) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!field) return;
    const added = box.current?.querySelector<HTMLElement>(`[data-field="${field}"]`);
    added?.scrollIntoView({ block: 'nearest' });
    added?.querySelector<HTMLElement>('input, textarea, button')?.focus();
  }, [field]);
  return box;
}
