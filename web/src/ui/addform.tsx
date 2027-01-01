// A task with everything about it in one go. The title reads its last words
// as every add line does; what is chosen below wins over what is typed.

import { CalendarDays, X } from 'lucide-preact';
import { useEffect, useId, useState } from 'preact/hooks';
import { call, useView } from '../client';
import { dayName, priorityName, readLength, readTime, toDay } from '../format';
import type { Sidebar } from '../types';
import { edit, say, undo } from './actions';
import { Calendar, Dropdown, IconButton, Popover, Switch, usePhone } from './parts';

interface Condition {
  id: string;
  name: string;
  category: string | null;
}

interface Moment {
  day: Date | null;
  time: string;
}

const NEVER: Moment = { day: null, time: '' };

/** A chosen day, and its time when one is typed. Nothing for a time that
 * can't be read. */
function read(moment: Moment): { day?: string; at?: number } | null {
  if (!moment.day) return {};
  if (!moment.time.trim()) return { day: toDay(moment.day) };
  const time = readTime(moment.time);
  if (!time) return null;
  const at = new Date(moment.day);
  at.setHours(time.hours, time.minutes, 0, 0);
  return { at: at.getTime() };
}

export function AddForm(props: {
  text?: string;
  listId?: string;
  today?: boolean;
  onDone: () => void;
}) {
  const id = useId();
  const phone = usePhone();
  const { data: sidebar } = useView<Sidebar>('view.sidebar');
  const { data: conditions } = useView<Condition[]>('view.conditionNames');
  const [text, setText] = useState(props.text ?? '');
  const [read_, setRead] = useState<{ labels: string[]; problem: string | null } | null>(null);
  const [listId, setListId] = useState(props.listId);
  const [due, setDue] = useState(NEVER);
  const [start, setStart] = useState(NEVER);
  const [takes, setTakes] = useState('');
  const [priority, setPriority] = useState('null');
  const [needs, setNeeds] = useState<string[]>([]);
  const [today, setToday] = useState(props.today ?? false);
  const [notes, setNotes] = useState('');
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    call<{ labels: string[]; problem: string | null }>('view.capture', { text }).then(
      (answer) => current && setRead(text.trim() ? answer : null),
      () => undefined,
    );
    return () => void (current = false);
  }, [text]);

  const lists = (sidebar?.lists ?? []).map((list) => ({
    value: list.id,
    label: list.name,
    color: list.color,
  }));
  const into = listId ?? sidebar?.lists.find((list) => list.inbox)?.id ?? '';

  const add = async () => {
    const [ends, begins] = [read(due), read(start)];
    const estimate = takes.trim() ? readLength(takes) : null;
    if (!ends || !begins) return setProblem('Write a time like 9:30 or 2pm.');
    if (takes.trim() && estimate === null) return setProblem('Write a length like 45m or 1h 30m.');
    try {
      await call('task.create', {
        text,
        listId: into || null,
        notes,
        dueDay: ends.day ?? null,
        dueAtMs: ends.at ?? null,
        startAtMs: begins.at ?? (start.day ? new Date(start.day).setHours(0, 0, 0, 0) : null),
        estimateSeconds: estimate,
        priority: priority === 'null' ? null : Number(priority),
        needs: needs.map((one) => [one]),
        today,
      });
    } catch (error) {
      return setProblem((error as Error).message);
    }
    props.onDone();
    say({
      text: `Added to ${lists.find((list) => list.value === into)?.label ?? 'the Inbox'}`,
      undo: () => void undo(),
    });
  };

  const hint = read_?.problem ?? (read_?.labels.length ? read_.labels.join(', ') : null);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void add();
      }}
    >
      <div class="panel-head">
        <h2>Add a task</h2>
        <IconButton icon={X} label="Close" onClick={props.onDone} />
      </div>
      <div class="add-fields">
        <input
          type="text"
          data-first
          class="field add-title"
          aria-label="Title"
          placeholder="Title"
          value={text}
          onInput={(event) => {
            setText(event.currentTarget.value);
            setProblem(null);
          }}
        />
        {hint ? (
          <p class={read_?.problem ? 'add-read problem' : 'add-read'} aria-live="polite">
            {hint}
          </p>
        ) : null}
        <div class="line">
          <span>List</span>
          <Dropdown label="List" options={lists} value={into} onChange={setListId} />
        </div>
        <When label="Due" value={due} onChange={setDue} />
        <When label="Starts" value={start} onChange={setStart} />
        <div class="line">
          <label for={`${id}-takes`}>Takes</label>
          <input
            id={`${id}-takes`}
            type="text"
            class="field mono"
            placeholder="45m"
            value={takes}
            onInput={(event) => setTakes(event.currentTarget.value)}
          />
        </div>
        <div class="line">
          <span>Priority</span>
          <Dropdown
            label="Priority"
            value={priority}
            options={[null, 1, 2, 3, 4, -4, -3, -2, -1].map((one) => ({
              value: String(one),
              label: priorityName(one),
            }))}
            onChange={setPriority}
          />
        </div>
        {conditions?.length ? (
          <div class="line">
            <span>Needs</span>
            <Needs conditions={conditions} value={needs} onChange={setNeeds} />
          </div>
        ) : null}
        <Switch label="Plan for today" on={today} onChange={setToday} />
        <textarea
          class="field"
          rows={phone ? 3 : 4}
          aria-label="Notes"
          placeholder="Notes"
          value={notes}
          onInput={(event) => setNotes(event.currentTarget.value)}
        />
        {problem ? (
          <p class="problem" role="alert">
            {problem}
          </p>
        ) : null}
      </div>
      <div class="buttons">
        <button type="button" class="button" onClick={props.onDone}>
          Cancel
        </button>
        <button type="submit" class="button primary" disabled={!text.trim()}>
          Add
        </button>
      </div>
    </form>
  );
}

function When(props: { label: string; value: Moment; onChange: (value: Moment) => void }) {
  const { day, time } = props.value;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <div class="line">
      <span>{props.label}</span>
      <div class="together">
        <button
          type="button"
          class="field dropdown"
          aria-haspopup="dialog"
          aria-expanded={anchor !== null}
          aria-label={`${props.label}: ${day ? dayName(day) : 'no day'}`}
          onClick={(event) => setAnchor(event.currentTarget)}
        >
          <span class={day ? undefined : 'quiet'}>{day ? dayName(day) : 'No day'}</span>
          <CalendarDays size={16} aria-hidden="true" />
        </button>
        {day ? (
          <>
            <input
              type="text"
              class="field mono time-field"
              aria-label={`${props.label} at`}
              placeholder="Any time"
              value={time}
              onInput={(event) => props.onChange({ day, time: event.currentTarget.value })}
            />
            <IconButton
              icon={X}
              label={`Clear ${props.label.toLowerCase()}`}
              onClick={() => props.onChange(NEVER)}
            />
          </>
        ) : null}
      </div>
      {anchor ? (
        <Popover anchor={anchor} label={props.label} onClose={() => setAnchor(null)}>
          <Calendar
            value={day}
            onPick={(picked) => {
              setAnchor(null);
              anchor.focus();
              props.onChange({ day: picked, time });
            }}
          />
        </Popover>
      ) : null}
    </div>
  );
}

function Needs(props: {
  conditions: Condition[];
  value: string[];
  onChange: (value: string[]) => void;
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const names = props.conditions.filter(({ id }) => props.value.includes(id)).map(({ name }) => name);
  return (
    <>
      <button
        type="button"
        class="field dropdown"
        aria-haspopup="dialog"
        aria-expanded={anchor !== null}
        aria-label={`Needs: ${names.join(', ') || 'nothing'}`}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        <span class={names.length ? undefined : 'quiet'}>{names.join(', ') || 'Nothing'}</span>
      </button>
      {anchor ? (
        <Popover anchor={anchor} label="Needs" fit onClose={() => setAnchor(null)}>
          <div class="needs-list">
            {props.conditions.map(({ id, name }) => (
              <Switch
                key={id}
                label={name}
                on={props.value.includes(id)}
                onChange={(on) =>
                  props.onChange(
                    on ? [...props.value, id] : props.value.filter((one) => one !== id),
                  )
                }
              />
            ))}
          </div>
        </Popover>
      ) : null}
    </>
  );
}
