// One task, in full: a pane beside the list, or a page on a phone.

import { ArrowLeft, CalendarDays, Trash2, X } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import {
  dayName,
  fromDay,
  length,
  needsText,
  priorityName,
  readLength,
  readTime,
  time,
  toDay,
} from '../format';
import type { TaskDetail } from '../types';
import { edit, moveToList, remove, say, toggle } from './actions';
import { AddTask } from './add';
import {
  Calendar,
  Dropdown,
  GrowingText,
  IconButton,
  Popover,
  Segments,
  Switch,
  TextField,
  Tick,
  usePhone,
} from './parts';
import { closeTask, openTask } from './router';
import { isDone, TaskRow, useListOptions } from './row';
import { Week } from './today';

const WEEKDAYS = [
  [2, 'Mon'],
  [3, 'Tue'],
  [4, 'Wed'],
  [5, 'Thu'],
  [6, 'Fri'],
  [7, 'Sat'],
  [1, 'Sun'],
] as const;

const PRIORITIES = [null, 1, 2, 3, 4, -4, -3, -2, -1];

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

function Editor(props: { task: TaskDetail }) {
  const { task } = props;
  const lists = useListOptions();
  const save = (patch: Record<string, unknown>) => void edit('task.edit', { id: task.id, patch });
  const done = isDone(task);
  return (
    <div class="editor">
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

      <section>
        <h2>When</h2>
        <Switch
          label="Planned for today"
          on={task.plannedToday}
          onChange={(on) => void edit('task.plan', { id: task.id, on })}
        />
        <Due task={task} save={save} />
        <Start task={task} save={save} />
        <TextField
          label="Takes"
          mono
          placeholder="45m"
          value={task.estimateSeconds ? length(task.estimateSeconds) : ''}
          onSave={(text) => {
            const seconds = readLength(text);
            if (text.trim() && seconds === null) {
              return say({ text: 'Write a length like 45m or 1h 30m.', problem: true });
            }
            save({ estimateSeconds: seconds });
          }}
        />
        <TextField
          label="Repeats"
          placeholder="every Monday"
          value={task.repeat ?? ''}
          onSave={(text) => save({ repeat: text.trim() || null })}
        />
        <Daily task={task} />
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
        {task.needs.length > 0 ? <p class="said">{needsText(task.needs)}</p> : null}
        {task.waitingOn ? <p class="said">Waiting on {task.waitingOn}</p> : null}
        {task.waitsFor.length > 0 ? (
          <div class="stack">
            <h3>Waits for</h3>
            {task.waitsFor.map((other) => (
              <button
                key={other.id}
                type="button"
                class="button"
                onClick={() => openTask(other.id)}
              >
                {other.title}
              </button>
            ))}
          </div>
        ) : null}
      </section>

      <section>
        <h2>Notes</h2>
        <GrowingText
          class="field notes"
          label="Notes"
          placeholder="Add notes"
          value={task.notes}
          onSave={(notes) => save({ notes })}
        />
        {task.links.length > 0 ? (
          <ul class="links">
            {task.links.map((link) => (
              <li key={link.url}>
                {/^https?:/i.test(link.url) ? (
                  <a href={link.url} target="_blank" rel="noopener noreferrer">
                    {link.title}
                  </a>
                ) : (
                  link.title
                )}
              </li>
            ))}
          </ul>
        ) : null}
      </section>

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
    </div>
  );
}

type Save = (patch: Record<string, unknown>) => void;

/** A day, chosen from a calendar. */
function DayButton(props: { label: string; day: Date | null; onPick: (day: Date) => void }) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <button
        type="button"
        class="field dropdown"
        aria-haspopup="dialog"
        aria-expanded={anchor !== null}
        aria-label={`${props.label}: ${props.day ? dayName(props.day) : 'no day'}`}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        <span>{props.day ? dayName(props.day) : 'Choose a day'}</span>
        <CalendarDays size={16} aria-hidden="true" />
      </button>
      {anchor ? (
        <Popover anchor={anchor} label={props.label} onClose={() => setAnchor(null)}>
          <Calendar
            value={props.day}
            onPick={(day) => {
              setAnchor(null);
              anchor.focus();
              props.onPick(day);
            }}
          />
        </Popover>
      ) : null}
    </>
  );
}

function at(day: Date, hours: number, minutes: number): number {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate(), hours, minutes).getTime();
}

/** The time of day a moment is set to, typed. */
function TimeField(props: { value: Date; onSave: (ms: number) => void }) {
  return (
    <TextField
      label="At"
      mono
      value={time(props.value)}
      onSave={(text) => {
        const read = readTime(text);
        if (!read) return say({ text: 'Write a time like 9:30 or 2pm.', problem: true });
        props.onSave(at(props.value, read.hours, read.minutes));
      }}
    />
  );
}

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

function Daily(props: { task: TaskDetail }) {
  const { task } = props;
  const plan = task.dailyPlan;
  const save = (weekdays: number[], targetSeconds: number | null) =>
    void edit('daily.save', { taskId: task.id, weekdays, targetSeconds });
  return (
    <>
      <Switch
        label="Daily"
        on={plan !== null}
        onChange={(on) => {
          if (on) save([1, 2, 3, 4, 5, 6, 7], null);
          else void edit('daily.stop', { id: task.id });
        }}
      />
      {plan ? (
        <>
          {plan.intervalDays ? (
            <p class="said">Every {plan.intervalDays} days</p>
          ) : (
            <div class="weekdays" role="group" aria-label="Days">
              {WEEKDAYS.map(([day, name]) => {
                const on = plan.weekdays.includes(day);
                return (
                  <button
                    key={day}
                    type="button"
                    aria-pressed={on}
                    onClick={() => {
                      const days = on
                        ? plan.weekdays.filter((other) => other !== day)
                        : [...plan.weekdays, day];
                      if (days.length === 0) {
                        return say({ text: 'A daily needs at least one day.', problem: true });
                      }
                      save(days, plan.targetSeconds);
                    }}
                  >
                    {name}
                  </button>
                );
              })}
            </div>
          )}
          {plan.intervalDays ? null : (
            <TextField
              label="A day’s worth"
              mono
              placeholder="30m"
              value={plan.targetSeconds ? length(plan.targetSeconds) : ''}
              onSave={(text) => {
                const seconds = readLength(text);
                if (text.trim() && seconds === null) {
                  return say({ text: 'Write a length like 45m or 1h 30m.', problem: true });
                }
                save(plan.weekdays, seconds);
              }}
            />
          )}
          {plan.recent ? (
            <div class="line">
              <span>Last 7 days</span>
              <Week recent={plan.recent} />
            </div>
          ) : null}
        </>
      ) : null}
    </>
  );
}

