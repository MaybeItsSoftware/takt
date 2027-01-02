// What a task does over and over: its repeat, its daily and the habit that
// can be, and the commitments made to it.

import { Plus, X } from 'lucide-preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { length, readLength } from '../format';
import type { Commitment, TaskDetail, HabitProgress as Progress, Span } from '../types';
import { edit, say, undo } from './actions';
import { DayButton, often, readCount, Weekdays } from './days';
import { Dropdown, IconButton, Segments, Switch, TextField } from './parts';
import { Week } from './today';

const EVERY_DAY = [1, 2, 3, 4, 5, 6, 7];

const REPEATS = [
  { value: '', label: 'Never' },
  { value: 'daily', label: 'Every day' },
  { value: 'weekdays', label: 'Every weekday' },
  { value: 'weekly', label: 'Every week' },
  { value: 'every 2 weeks', label: 'Every 2 weeks' },
  ...['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'].map((day) => ({
    value: `every ${day.toLowerCase()}`,
    label: `Every ${day}`,
  })),
];

export function Repeats(props: { task: TaskDetail; save: (rule: string | null) => void }) {
  const { task, save } = props;
  // A daily comes round by itself.
  if (task.habit && !task.repeat) return null;
  const rule = task.repeatRule ?? task.repeat ?? '';
  const preset = REPEATS.some((one) => one.value === rule);
  const counted = /^every (\d+) (day|week)s$/.exec(rule);
  const options = [
    ...REPEATS,
    { value: preset || !counted ? 'every 3 days' : rule, label: 'Another number of days' },
    ...(preset || counted ? [] : [{ value: rule, label: rule }]),
  ];
  return (
    <>
      <div class="line">
        <span>Repeats</span>
        <Dropdown
          label="Repeats"
          options={options}
          value={rule}
          onChange={(value) => save(value || null)}
        />
      </div>
      {counted && !preset ? (
        <Every
          count={Number(counted[1])}
          unit={counted[2] === 'week' ? 'weeks' : 'days'}
          onChange={(count, unit) =>
            save(count === 1 ? (unit === 'days' ? 'daily' : 'weekly') : `every ${count} ${unit}`)
          }
        />
      ) : null}
    </>
  );
}

type Unit = 'days' | 'weeks';

function Every(props: {
  count: number;
  unit?: Unit;
  onChange: (count: number, unit: Unit) => void;
}) {
  const unit = props.unit ?? 'days';
  return (
    <div class="every">
      <TextField
        label="Every"
        mono
        value={String(props.count)}
        onSave={(text) => {
          const count = readCount(text, 365);
          if (!count) return say({ text: 'Write a number of days, up to 365.', problem: true });
          props.onChange(count, unit);
        }}
      />
      {props.unit ? (
        <Segments
          label="Counted in"
          value={unit}
          options={[
            { value: 'days', label: 'Days' },
            { value: 'weeks', label: 'Weeks' },
          ]}
          onChange={(next) => props.onChange(props.count, next)}
        />
      ) : (
        <span>days</span>
      )}
    </div>
  );
}

/** Days of the week, or every so many days. */
function Often(props: {
  days: number[];
  interval: number | null;
  onChange: (days: number[], interval: number | null) => void;
}) {
  return (
    <>
      <div class="line">
        <span>How often</span>
        <Segments
          label="How often"
          value={props.interval ? 'every' : 'days'}
          options={[
            { value: 'days', label: 'On days' },
            { value: 'every', label: 'Every few days' },
          ]}
          onChange={(kind) =>
            props.onChange(props.days.length ? props.days : EVERY_DAY, kind === 'every' ? 2 : null)
          }
        />
      </div>
      {props.interval ? (
        <Every count={props.interval} onChange={(count) => props.onChange(props.days, count)} />
      ) : (
        <Weekdays days={props.days} onChange={(days) => props.onChange(days, null)} />
      )}
    </>
  );
}

export function Daily(props: { task: TaskDetail; goal: boolean }) {
  const { task } = props;
  const { dailyPlan: plan, habit } = task;
  const save = (weekdays: number[], targetSeconds: number | null) =>
    void edit('daily.save', { taskId: task.id, weekdays, targetSeconds });
  return (
    <>
      <Switch
        label="Daily"
        on={plan !== null}
        onChange={(on) => {
          if (on) save(EVERY_DAY, null);
          else void edit('turn.stop', { id: task.id });
        }}
      />
      {plan && habit ? (
        <>
          <Often
            days={plan.weekdays}
            interval={plan.intervalDays}
            onChange={(weekdays, intervalDays) =>
              void edit('habit.often', { id: task.id, weekdays, intervalDays })
            }
          />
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
          <Habit task={task} />
          {props.goal ? <Goal task={task} /> : null}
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

const PLACEMENTS = [
  { value: 'today', label: 'Today' },
  { value: 'this-week', label: 'This week' },
  { value: 'waiting-on', label: 'Waiting on' },
];

/** Where a habit's turns land on the board, and what becomes of them. */
function Habit(props: { task: TaskDetail }) {
  const habit = props.task.habit!;
  const save = (change: Record<string, unknown>) =>
    void edit('habit.set', { id: props.task.id, ...change });
  const ends = habit.expiresAtMs === null ? null : new Date(habit.expiresAtMs);
  return (
    <>
      <div class="line">
        <span>Appears in</span>
        <Dropdown
          label="Appears in"
          value={habit.placement ?? ''}
          options={habit.placement ? PLACEMENTS : [{ value: '', label: 'Dailies only' }, ...PLACEMENTS]}
          onChange={(placement) => placement && save({ placement })}
        />
      </div>
      {habit.placement ? (
        <>
          <div class="line">
            <span>If missed</span>
            <Dropdown
              label="If missed"
              value={habit.dropsAtDayEnd ? 'drop' : 'keep'}
              options={[
                { value: 'drop', label: 'Gone at the day’s end' },
                { value: 'keep', label: 'Stays until done' },
              ]}
              onChange={(value) => save({ dropsAtDayEnd: value === 'drop' })}
            />
          </div>
          <div class="line">
            <span>Ends</span>
            <Dropdown
              label="Ends"
              value={habit.expiry}
              options={[
                { value: 'never', label: 'Never' },
                { value: 'date', label: 'On a day' },
                ...(habit.source
                  ? [{ value: 'source', label: `When “${habit.source}” is done` }]
                  : []),
              ]}
              onChange={(expiry) => {
                const inAMonth = new Date();
                inAMonth.setMonth(inAMonth.getMonth() + 1);
                save({ expiry, expiresAtMs: expiry === 'date' ? inAMonth.getTime() : null });
              }}
            />
          </div>
          {ends && habit.expiry === 'date' ? (
            <div class="line">
              <span>Ends on</span>
              <DayButton
                label="Ends on"
                day={ends}
                onPick={(day) => save({ expiry: 'date', expiresAtMs: day.getTime() })}
              />
            </div>
          ) : null}
        </>
      ) : null}
    </>
  );
}

const GOALS = [
  ['daily', 'A day'],
  ['weekly', 'A week'],
  ['monthly', 'A month'],
  ['total', 'In all'],
] as const;

/** A daily counted in pages or words rather than time. */
function Goal(props: { task: TaskDetail }) {
  const habit = props.task.habit!;
  const save = (change: Record<string, unknown>) =>
    void edit('habit.goal', { id: props.task.id, ...change });
  return (
    <>
      <TextField
        label="Counted in"
        placeholder="pages"
        value={habit.unit ?? ''}
        onSave={(text) => save({ unit: text.trim() || null })}
      />
      {habit.unit
        ? GOALS.map(([field, label]) => (
            <TextField
              key={field}
              label={label}
              mono
              placeholder={habit.unit!}
              value={habit[field] === null ? '' : String(habit[field])}
              onSave={(text) => {
                const count = Number(text.replace(/,/g, ''));
                if (text.trim() && !(count > 0)) {
                  return say({ text: 'Write a number above nought.', problem: true });
                }
                save({ [field]: text.trim() ? count : null });
              }}
            />
          ))
        : null}
    </>
  );
}

/** The regular work promised to a task, each a subtask that comes round. */
export function Commitments(props: { task: TaskDetail }) {
  const { task } = props;
  const [open, setOpen] = useState<Commitment | 'new' | null>(null);
  return (
    <div class="line tall">
      <span>Committed to</span>
      <div class="stack">
        {task.commitments.map((one) => (
          <div key={one.taskId} class="item">
            <button type="button" class="button choose" onClick={() => setOpen(one)}>
              <span>{one.title}</span>
              <small>{often(one.weekdays, one.intervalDays)}</small>
            </button>
            <IconButton
              icon={X}
              label={`Stop ${one.title}`}
              onClick={async () => {
                if ((await edit('commitment.stop', { id: one.taskId })) === undefined) return;
                say({ text: `Stopped “${one.title}”`, undo: () => void undo() });
              }}
            />
          </div>
        ))}
        {task.commitments.length === 0 ? (
          <button type="button" class="button choose" onClick={() => setOpen('new')}>
            <Plus size={16} aria-hidden="true" />
            <span>Work on it regularly</span>
          </button>
        ) : null}
      </div>
      {open ? (
        <CommitmentDialog
          task={task}
          commitment={open === 'new' ? null : open}
          onClose={() => setOpen(null)}
        />
      ) : null}
    </div>
  );
}

function CommitmentDialog(props: {
  task: TaskDetail;
  commitment: Commitment | null;
  onClose: () => void;
}) {
  const { task, commitment } = props;
  const box = useRef<HTMLDialogElement>(null);
  const id = useId();
  const [title, setTitle] = useState(commitment?.title ?? task.title);
  const [days, setDays] = useState(commitment?.weekdays ?? EVERY_DAY);
  const [interval, setInterval] = useState(commitment?.intervalDays ?? null);
  const [ends, setEnds] = useState(commitment?.expiresAtMs ?? null);
  const [stacks, setStacks] = useState(commitment?.stacks ?? false);
  useEffect(() => box.current?.showModal(), []);
  return (
    <dialog ref={box} class="ask form" aria-label="Commitment" onClose={props.onClose}>
      <h2>{commitment ? 'Change the commitment' : 'Work on it regularly'}</h2>
      <div class="line">
        <label for={id}>Name</label>
        <input
          id={id}
          type="text"
          class="field"
          value={title}
          onInput={(event) => setTitle(event.currentTarget.value)}
        />
      </div>
      <Often
        days={days}
        interval={interval}
        onChange={(next, every) => {
          setDays(next);
          setInterval(every);
        }}
      />
      <div class="line">
        <span>Ends</span>
        <Segments
          label="Ends"
          value={ends === null ? 'task' : 'day'}
          options={[
            { value: 'task', label: 'With the task' },
            { value: 'day', label: 'On a day' },
          ]}
          onChange={(kind) => {
            const inAMonth = new Date();
            inAMonth.setMonth(inAMonth.getMonth() + 1);
            setEnds(kind === 'day' ? inAMonth.getTime() : null);
          }}
        />
      </div>
      {ends === null ? null : (
        <div class="line">
          <span>Ends on</span>
          <DayButton
            label="Ends on"
            day={new Date(ends)}
            onPick={(day) => setEnds(day.getTime())}
          />
        </div>
      )}
      <Switch label="Missed days stay owed" on={stacks} onChange={setStacks} />
      <div class="buttons">
        <button type="button" class="button" onClick={() => box.current?.close()}>
          Cancel
        </button>
        <button
          type="button"
          class="button primary"
          disabled={!title.trim()}
          onClick={async () => {
            const saved = await edit('commitment.save', {
              id: task.id,
              commitmentId: commitment?.taskId ?? null,
              title: title.trim(),
              weekdays: days,
              intervalDays: interval,
              expiresAtMs: ends,
              stacks,
            });
            if (saved !== undefined) box.current?.close();
          }}
        >
          Save
        </button>
      </div>
    </dialog>
  );
}

const count = (value: number) => String(Math.round(value * 10) / 10);

/** How a daily is going, over the spans its goals are for. */
export function HabitProgress(props: { progress: Progress }) {
  const { progress } = props;
  const { unit } = progress;
  const line = (label: string, span: Span) => {
    const counted = span.metricTarget !== null && span.metricTarget > 0;
    const [done, of] = counted
      ? [span.metricDone ?? 0, span.metricTarget!]
      : [span.done, span.scheduled];
    const said = counted
      ? `${count(done)} of ${count(of)} ${unit ?? ''}`.trim()
      : `${done} of ${of} ${of === 1 ? 'day' : 'days'}`;
    return (
      <div class="going" key={label}>
        <span>{label}</span>
        <span class="mono">
          {said}
          {span.seconds > 0 ? `, ${length(span.seconds)}` : ''}
        </span>
        <progress max={of || 1} value={Math.min(done, of)} aria-label={`${label}: ${said}`} />
      </div>
    );
  };
  const { goal, latest } = progress;
  return (
    <section>
      <h2>Progress</h2>
      {line('Today', progress.today)}
      {line(progress.rolling ? 'Last 7 days' : 'This week', progress.week)}
      {line(progress.rolling ? 'Last 30 days' : 'This month', progress.month)}
      {goal !== null && goal > 0 ? (
        <div class="going">
          <span>In all</span>
          <span class="mono">
            {count(latest ?? 0)} of {count(goal)} {unit}
          </span>
          <progress max={goal} value={Math.min(latest ?? 0, goal)} aria-label="In all" />
        </div>
      ) : null}
      {progress.sessions > 0 ? (
        <p class="quiet">
          Done {progress.sessions === 1 ? 'once' : `${progress.sessions} times`}
          {progress.seconds > 0 ? `, ${length(progress.seconds)} in all` : ''}
        </p>
      ) : null}
    </section>
  );
}
