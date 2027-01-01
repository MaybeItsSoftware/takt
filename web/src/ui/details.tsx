// One task, in full: a pane beside the list, or a page on a phone.

import { ArrowLeft, Maximize2, Plus, Trash2, X } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import { fromDay, length, priorityName, readLength, toDay } from '../format';
import type { TaskDetail } from '../types';
import { change, edit, moveToList, remove, say, toggle } from './actions';
import { AddTask } from './add';
import { at, DayButton, readCount, TimeField } from './days';
import { Commitments, Daily, Repeats, HabitProgress } from './habit';
import {
  AgentContext,
  AssignedTo,
  BlockedBy,
  Blocks,
  BoardColumn,
  Links,
  MatrixPlace,
  Past,
  PlacesOf,
  useArrival,
  WaitingOn,
} from './more';
import { groupText, Needs } from './needs';
import { NotesDialog } from './notes';
import {
  Dropdown,
  GrowingText,
  IconButton,
  Menu,
  Segments,
  Switch,
  TextField,
  Tick,
  usePhone,
  type MenuItem,
} from './parts';
import { closeTask, openTask } from './router';
import { isDone, TaskRow, useListOptions } from './row';

const PRIORITIES = [null, 1, 2, 3, 4, -4, -3, -2, -1];

/** The fields drawn only when set, or when asked for. */
type Extra =
  | 'needs'
  | 'blocked'
  | 'waiting'
  | 'links'
  | 'sitting'
  | 'times'
  | 'goal'
  | 'commit'
  | 'column'
  | 'matrix'
  | 'places'
  | 'context';

export function Details(props: { id: string }) {
  const { data: task, error } = useView<TaskDetail>('view.task', { id: props.id });
  const phone = usePhone();
  return (
    <aside class="details" aria-label="Task details">
      <header class="bar">
        {phone ? <IconButton icon={ArrowLeft} label="Back" onClick={closeTask} /> : null}
        <h1>Details</h1>
        {task ? (
          <IconButton
            icon={Trash2}
            label="Delete task"
            onClick={async () => {
              if (await remove(task)) closeTask();
            }}
          />
        ) : null}
        {phone ? null : <IconButton icon={X} label="Close details" onClick={closeTask} />}
      </header>
      {error ? <p class="empty">{error.message}</p> : null}
      {task ? <Editor key={task.id} task={task} /> : null}
    </aside>
  );
}

function isSet(task: TaskDetail): Record<Extra, boolean> {
  const { habit } = task;
  return {
    needs: task.groups.length > 0,
    blocked: task.waitsFor.length > 0,
    waiting: task.waitingOn !== null,
    links: task.links.length > 0,
    sitting: task.minimumBlockSeconds !== null || task.singleSitting,
    times: task.timesTarget !== null && task.timesTarget > 1,
    goal: !!habit && [habit.unit, habit.daily, habit.weekly, habit.total].some((one) => one !== null),
    commit: task.commitments.length > 0,
    column: task.board.column !== null,
    matrix: task.quadrant !== null,
    places: task.places.length > 0,
    context: task.agentContext !== '',
  };
}

const MENU: { field: Extra; label: string; apart?: boolean }[] = [
  { field: 'blocked', label: 'Blocked by' },
  { field: 'waiting', label: 'Waiting on' },
  { field: 'needs', label: 'What it needs' },
  { field: 'places', label: 'Place' },
  { field: 'links', label: 'Link' },
  { field: 'sitting', label: 'Shortest sitting', apart: true },
  { field: 'times', label: 'Times to do it' },
  { field: 'goal', label: 'Goal in pages or words' },
  { field: 'commit', label: 'Regular work on it' },
  { field: 'column', label: 'Board column', apart: true },
  { field: 'matrix', label: 'Matrix place' },
  { field: 'context', label: 'Agent context' },
];

function Editor(props: { task: TaskDetail }) {
  const { task } = props;
  const lists = useListOptions();
  const [asked, setAsked] = useState<Extra[]>([]);
  const [adding, setAdding] = useState<HTMLElement | null>(null);
  const [notes, setNotes] = useState(false);
  const pane = useArrival(asked[asked.length - 1] ?? null);
  const save = (patch: Record<string, unknown>) => void change(task, patch);
  const done = isDone(task);
  const set = isSet(task);
  const shows = (field: Extra) => set[field] || asked.includes(field);
  const needed = task.groups.length > 0 || set.sitting;
  const items: MenuItem[] = MENU.filter(
    ({ field }) =>
      !shows(field) &&
      (field !== 'goal' || task.habit) &&
      // A daily is regular already, and a commitment can't have its own.
      (field !== 'commit' || !task.habit),
  ).map(({ field, label, apart }) => ({
    label,
    apart,
    onPick: () => setAsked((now) => [...now.filter((one) => one !== field), field]),
  }));
  if (needed && task.descendants > 0) {
    items.push({
      label: 'Copy what it needs to subtasks',
      apart: true,
      onPick: async () => {
        if ((await edit('needs.copyDown', { id: task.id })) === undefined) return;
        say({ text: 'Copied to the subtasks' });
      },
    });
  }
  const lengthField = (label: string, seconds: number | null, field: string) => (
    <TextField
      label={label}
      mono
      placeholder="45m"
      value={seconds ? length(seconds) : ''}
      onSave={(text) => {
        const read = readLength(text);
        if (text.trim() && read === null) {
          return say({ text: 'Write a length like 45m or 1h 30m.', problem: true });
        }
        save({ [field]: read });
      }}
    />
  );
  return (
    <div class="editor" ref={pane}>
      <div class="editor-title">
        <Tick
          done={done}
          cancelled={task.status === 'cancelled'}
          label={done ? 'Reopen' : 'Complete'}
          onToggle={() => void toggle(task)}
        />
        <GrowingText
          single
          class="title-box"
          label="Title"
          value={task.title}
          onSave={(title) => title.trim() && save({ title: title.trim() })}
        />
      </div>
      {task.parent ? (
        <div class="line">
          <span>Part of</span>
          <button type="button" class="button" onClick={() => openTask(task.parent!.id)}>
            {task.parent.title}
          </button>
        </div>
      ) : null}
      <div class="line">
        <span>List</span>
        <Dropdown
          label="List"
          options={lists}
          value={task.listId}
          onChange={(id) => {
            const list = lists.find((option) => option.value === id);
            if (list) void moveToList(task, { id, name: list.label });
          }}
        />
      </div>
      <AssignedTo task={task} />

      <section>
        <h2>When</h2>
        <Switch
          label="Planned for today"
          on={task.plannedToday}
          onChange={(on) => void edit('task.plan', { id: task.id, on })}
        />
        <Due task={task} save={save} />
        <Start task={task} save={save} />
        {lengthField('Takes', task.estimateSeconds, 'estimateSeconds')}
        {shows('sitting') ? (
          <div data-field="sitting">
            {lengthField('At least', task.minimumBlockSeconds, 'minimumBlockSeconds')}
            <Switch
              label="Finish in one sitting"
              on={task.singleSitting}
              onChange={(singleSitting) => save({ singleSitting })}
            />
          </div>
        ) : null}
        <Repeats task={task} save={(repeat) => save({ repeat })} />
        <Daily task={task} goal={shows('goal')} />
      </section>

      <section>
        <h2>Plan</h2>
        <div class="line">
          <span>Priority</span>
          <Dropdown
            label="Priority"
            value={String(task.priority)}
            options={PRIORITIES.map((priority) => ({
              value: String(priority),
              label: priorityName(priority),
            }))}
            onChange={(value) => save({ priority: value === 'null' ? null : Number(value) })}
          />
        </div>
        <TextField
          label="Tags"
          placeholder="work, errand"
          value={task.tags.join(', ')}
          onSave={(text) =>
            save({
              tags: text
                .split(',')
                .map((tag) => tag.trim().replace(/^#/, ''))
                .filter(Boolean),
            })
          }
        />
        {shows('blocked') ? (
          <div data-field="blocked">
            <BlockedBy task={task} />
          </div>
        ) : null}
        {task.blocks.length > 0 ? <Blocks task={task} /> : null}
        {shows('waiting') ? (
          <div data-field="waiting">
            <WaitingOn task={task} />
          </div>
        ) : null}
        {shows('needs') ? (
          <div data-field="needs">
            <Needs task={task} />
          </div>
        ) : null}
        {task.inherited.map((from) => (
          <div key={from.listName} class="line">
            <span>List needs</span>
            <span>
              {from.groups.map(groupText).join(', ')}, from {from.listName}
            </span>
          </div>
        ))}
        {shows('places') ? (
          <div data-field="places">
            <PlacesOf task={task} />
          </div>
        ) : null}
        {shows('links') ? (
          <div data-field="links">
            <Links task={task} />
          </div>
        ) : null}
        {shows('times') ? (
          <div data-field="times">
            <TextField
              label="Times"
              mono
              placeholder="3"
              value={set.times ? String(task.timesTarget) : ''}
              onSave={(text) => {
                const times = readCount(text, 99);
                if (text.trim() && !times) {
                  return say({ text: 'Write a number of times, up to 99.', problem: true });
                }
                void edit('times.set', { id: task.id, times });
              }}
            />
          </div>
        ) : null}
        {shows('commit') ? (
          <div data-field="commit">
            <Commitments task={task} />
          </div>
        ) : null}
        {shows('column') ? (
          <div data-field="column">
            <BoardColumn task={task} />
          </div>
        ) : null}
        {shows('matrix') ? (
          <div data-field="matrix">
            <MatrixPlace task={task} />
          </div>
        ) : null}
        {items.length > 0 ? (
          <div class="add-detail">
            <button
              type="button"
              class="button"
              aria-haspopup="menu"
              aria-expanded={adding !== null}
              onClick={(event) => setAdding(event.currentTarget)}
            >
              <Plus size={16} aria-hidden="true" />
              Add a detail
            </button>
          </div>
        ) : null}
        {adding ? (
          <Menu
            anchor={adding}
            label="Add a detail"
            items={items}
            onClose={() => setAdding(null)}
          />
        ) : null}
      </section>

      <section>
        <div class="heading">
          <h2>Notes</h2>
          <IconButton icon={Maximize2} label="Notes at full size" onClick={() => setNotes(true)} />
        </div>
        <GrowingText
          class="field notes"
          label="Notes"
          placeholder="Add notes"
          value={task.notes}
          onSave={(notes) => save({ notes })}
        />
        {notes ? (
          <NotesDialog
            title={task.title}
            value={task.notes}
            onSave={(notes) => save({ notes })}
            onClose={() => setNotes(false)}
          />
        ) : null}
      </section>

      {shows('context') ? (
        <div data-field="context">
          <AgentContext task={task} />
        </div>
      ) : null}

      <section>
        <h2>Subtasks</h2>
        <div class="rows">
          {task.subtasks.map((subtask) => (
            <TaskRow key={subtask.id} row={subtask} selected={false} order />
          ))}
        </div>
        <AddTask
          into={{ listId: task.listId, parentId: task.id }}
          label="Add a subtask"
          placeholder="Add a subtask"
        />
      </section>
      {task.progress ? <HabitProgress progress={task.progress} /> : null}
      <Past task={task} />
    </div>
  );
}

type Save = (patch: Record<string, unknown>) => void;

function Due(props: { task: TaskDetail; save: Save }) {
  const { task, save } = props;
  const kind = task.dueDay ? 'day' : task.dueAtMs !== null ? 'time' : 'none';
  const day = task.dueDay
    ? fromDay(task.dueDay)
    : task.dueAtMs !== null
      ? new Date(task.dueAtMs)
      : null;
  return (
    <>
      <div class="line">
        <span>Due</span>
        <Segments
          label="Due"
          value={kind}
          options={[
            { value: 'none', label: 'None' },
            { value: 'day', label: 'Day' },
            { value: 'time', label: 'Time' },
          ]}
          onChange={(next) => {
            const from = day ?? new Date();
            if (next === 'none') save(task.dueDay ? { dueDay: null } : { dueAtMs: null });
            if (next === 'day') save({ dueDay: toDay(from) });
            if (next === 'time') save({ dueAtMs: at(from, 17, 0) });
          }}
        />
      </div>
      {day ? (
        <div class="line">
          <span>Due on</span>
          <DayButton
            label="Due on"
            day={day}
            onPick={(picked) =>
              save(
                kind === 'day'
                  ? { dueDay: toDay(picked) }
                  : { dueAtMs: at(picked, day.getHours(), day.getMinutes()) },
              )
            }
          />
        </div>
      ) : null}
      {kind === 'time' && day ? (
        <TimeField value={day} onSave={(ms) => save({ dueAtMs: ms })} />
      ) : null}
    </>
  );
}

function Start(props: { task: TaskDetail; save: Save }) {
  const { task, save } = props;
  const start = task.startAtMs === null ? null : new Date(task.startAtMs);
  return (
    <>
      <div class="line">
        <span>Starts</span>
        <span class="together">
          <DayButton
            label="Starts"
            day={start}
            onPick={(day) =>
              save({ startAtMs: at(day, start?.getHours() ?? 9, start?.getMinutes() ?? 0) })
            }
          />
          {start ? (
            <IconButton icon={X} label="Clear the start" onClick={() => save({ startAtMs: null })} />
          ) : null}
        </span>
      </div>
      {start ? <TimeField value={start} onSave={(ms) => save({ startAtMs: ms })} /> : null}
    </>
  );
}
