// One task, as Today, a list, a search and a board card draw it.

import {
  ArrowDown,
  ArrowUp,
  CalendarClock,
  CalendarDays,
  CircleX,
  ClipboardPen,
  EllipsisVertical,
  FileText,
  FolderInput,
  IndentDecrease,
  IndentIncrease,
  ListTree,
  Play,
  Repeat,
  RotateCcw,
  Sun,
  Timer,
  Trash2,
} from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import { due, dayName, length, time, toDay } from '../format';
import type { Row, Sidebar } from '../types';
import { change, edit, moveToList, remove, say, setStatus, toggle, useLingering } from './actions';
import { Dot, IconButton, Menu, Options, Tick, type MenuItem, type Option } from './parts';
import { LogTimePanel, PutOffPanel, StartPanel } from './panels';
import { reveal } from './commands';
import { openTask } from './router';

/** Whether a row is drawn ticked: a daily is, for the day. */
export const isDone = (row: Row) => row.status !== 'open' || row.dailyDone === true;

/** The small things after a title: each only when there is something to say. */
export function Facts(props: {
  row: Row;
  list?: boolean;
  lead?: string | null;
  logged?: number;
}) {
  const { row } = props;
  const when = due(row);
  const starts = row.startAtMs !== null && row.startAtMs > Date.now() ? new Date(row.startAtMs) : null;
  return (
    <span class="facts">
      {props.lead ? <span>{props.lead}</span> : null}
      {row.blocked ? <span>Blocked</span> : null}
      {row.waitingOn ? <span>Waiting on {row.waitingOn}</span> : null}
      {row.tags.map((tag) => (
        <span key={tag} class="tag">
          #{tag}
        </span>
      ))}
      {row.priority !== null ? (
        <span class={row.priority === 1 ? 'priority first' : 'priority'}>
          {row.priority > 0 ? `P${row.priority}` : row.priority}
        </span>
      ) : null}
      {starts ? (
        <span>
          From {dayName(starts) === 'Today' ? time(starts) : `${dayName(starts)} ${time(starts)}`}
        </span>
      ) : null}
      {when ? (
        <span class={when.overdue ? 'overdue' : undefined}>
          {when.overdue && when.text !== 'Yesterday' ? `Overdue, ${when.text}` : when.text}
        </span>
      ) : null}
      {row.repeats || row.daily ? (
        <span>
          <Repeat size={12} aria-label={row.daily ? 'Daily' : 'Repeats'} />
        </span>
      ) : null}
      {row.hasNotes ? (
        <span>
          <FileText size={12} aria-label="Has notes" />
        </span>
      ) : null}
      {row.timesTarget !== null && row.timesTarget > 1 && !row.daily ? (
        <span class="mono">
          {row.timesDone ?? 0}/{row.timesTarget}
        </span>
      ) : null}
      {row.estimateSeconds || props.logged ? (
        <span
          class={
            row.estimateSeconds && (props.logged ?? 0) > row.estimateSeconds ? 'mono over' : 'mono'
          }
        >
          {props.logged ? length(props.logged) : null}
          {props.logged && row.estimateSeconds ? '/' : null}
          {row.estimateSeconds ? length(row.estimateSeconds) : null}
        </span>
      ) : null}
      {props.list && row.listName ? (
        <span class="list-name">
          <Dot color={row.listColor} />
          {row.listName}
        </span>
      ) : null}
    </span>
  );
}

/** The lists a task can go to, in the sidebar's order. */
export function useListOptions(): Option[] {
  const { data } = useView<Sidebar>('view.sidebar');
  return (data?.lists ?? []).map((list) => ({
    value: list.id,
    label: list.name,
    color: list.color,
  }));
}

/** Everything a row's menu can do that doesn't need the details open. */
export function TaskMenu(props: {
  row: Row;
  planned?: boolean;
  /** In a list, where a task has neighbours to move among. */
  order?: boolean;
  more?: MenuItem[];
}) {
  const { row } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [moving, setMoving] = useState<HTMLElement | null>(null);
  const [panel, setPanel] = useState<{
    kind: 'start' | 'log' | 'putOff';
    anchor: HTMLElement;
  } | null>(null);
  const opens = (kind: 'start' | 'log' | 'putOff') => (from: HTMLElement) =>
    setPanel({ kind, anchor: from });
  const lists = useListOptions();
  const plan = async (on: boolean) => {
    if ((await edit('task.plan', { id: row.id, on })) === undefined) return;
    say({ text: on ? 'Planned for today' : 'Taken off today' });
  };
  const dueIn = (days: number) => {
    const day = new Date();
    day.setDate(day.getDate() + days);
    void change(row, { dueDay: toDay(day) });
  };
  const items: MenuItem[] = [
    ...(props.more ?? []),
    props.planned
      ? { label: 'Take off today', icon: Sun, onPick: () => void plan(false) }
      : { label: 'Plan for today', icon: Sun, onPick: () => void plan(true) },
    ...(row.status === 'open' && !row.isList
      ? [
          { label: 'Put off', icon: CalendarClock, onPick: opens('putOff') },
          { label: 'Focus for', icon: Timer, apart: true, onPick: opens('start') },
          { label: 'Log time worked', icon: ClipboardPen, onPick: opens('log') },
        ]
      : []),
    { label: 'Due today', icon: CalendarDays, apart: true, onPick: () => dueIn(0) },
    { label: 'Due tomorrow', icon: CalendarDays, onPick: () => dueIn(1) },
    ...(props.order
      ? [
          {
            label: 'Move up',
            icon: ArrowUp,
            apart: true,
            onPick: () => void edit('task.shift', { id: row.id, by: -1 }),
          },
          {
            label: 'Move down',
            icon: ArrowDown,
            onPick: () => void edit('task.shift', { id: row.id, by: 1 }),
          },
          {
            label: 'Make a subtask of the one above',
            icon: IndentIncrease,
            onPick: () => void edit('task.indent', { id: row.id, by: 1 }),
          },
          ...(row.parentId
            ? [
                {
                  label: 'Move out of its parent',
                  icon: IndentDecrease,
                  onPick: () => void edit('task.indent', { id: row.id, by: -1 }),
                },
              ]
            : []),
        ]
      : []),
    ...(props.order
      ? []
      : [{ label: 'Show in its list', icon: ListTree, onPick: () => void reveal(row.id) }]),
    {
      label: 'Move to a list',
      icon: FolderInput,
      apart: true,
      onPick: setMoving,
    },
    row.status === 'cancelled'
      ? { label: 'Reinstate', icon: RotateCcw, onPick: () => void setStatus(row, 'open') }
      : { label: 'Cancel', icon: CircleX, onPick: () => void setStatus(row, 'cancelled') },
    { label: 'Delete', icon: Trash2, danger: true, onPick: () => void remove(row) },
  ];
  return (
    <>
      <IconButton
        icon={EllipsisVertical}
        label={`Options for ${row.title}`}
        class="row-menu"
        expanded={anchor !== null}
        onClick={(event) => {
          event.stopPropagation();
          setAnchor(event.currentTarget as HTMLElement);
        }}
      />
      {anchor && !moving ? (
        <Menu
          anchor={anchor}
          label={`Options for ${row.title}`}
          items={items}
          onClose={() => setAnchor(null)}
        />
      ) : null}
      {moving ? (
        <Options
          anchor={moving}
          label="Lists"
          options={lists}
          value={row.listId}
          onPick={(list) => void moveToList(row, { id: list.value, name: list.label })}
          onClose={() => setMoving(null)}
        />
      ) : null}
      {panel?.kind === 'start' ? (
        <StartPanel
          anchor={panel.anchor}
          row={row}
          suggested={row.estimateSeconds}
          onClose={() => setPanel(null)}
        />
      ) : null}
      {panel?.kind === 'log' ? (
        <LogTimePanel anchor={panel.anchor} row={row} onClose={() => setPanel(null)} />
      ) : null}
      {panel?.kind === 'putOff' ? (
        <PutOffPanel anchor={panel.anchor} row={row} onClose={() => setPanel(null)} />
      ) : null}
    </>
  );
}

export function TaskRow(props: {
  row: Row;
  selected: boolean;
  list?: boolean;
  lead?: string | null;
  planned?: boolean;
  order?: boolean;
  /** Before the tick: a fold arrow, or the space where one would be. */
  before?: ComponentChildren;
  /** After the facts: a daily's progress. */
  after?: ComponentChildren;
  logged?: number;
  /** Draws a start button, for a focus timer on the task. */
  onStart?: (anchor: HTMLElement) => void;
  /** More for the row's menu, before the rest. */
  more?: MenuItem[];
  /** In place of the title, while it is being renamed. */
  title?: ComponentChildren;
}) {
  const { row } = props;
  const lingering = useLingering();
  const done = isDone(row) || lingering.has(row.id);
  return (
    <div
      class={`row ${props.selected ? 'selected' : ''} ${done ? 'done' : ''}`}
      data-task={row.id}
      onClick={() => openTask(row.id)}
    >
      {props.before}
      <Tick
        done={done}
        cancelled={row.status === 'cancelled'}
        label={done ? `Reopen ${row.title}` : `Complete ${row.title}`}
        onToggle={() => void toggle(row)}
      />
      {props.title ?? (
        <button
          type="button"
          class="row-open"
          aria-current={props.selected ? 'true' : undefined}
          onClick={(event) => {
            event.stopPropagation();
            openTask(row.id);
          }}
        >
          <span class="row-title">{row.title}</span>
          <Facts row={row} list={props.list} lead={props.lead} logged={props.logged} />
        </button>
      )}
      {props.after}
      <TaskMenu row={row} planned={props.planned} order={props.order} more={props.more} />
      {props.onStart && !done ? (
        <IconButton
          icon={Play}
          label={`Start focus on ${row.title}`}
          class="start"
          onClick={(event) => {
            event.stopPropagation();
            props.onStart?.(event.currentTarget as HTMLElement);
          }}
        />
      ) : null}
    </div>
  );
}
