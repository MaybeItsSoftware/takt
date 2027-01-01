// The small panels a row's menu opens: a length to focus for, time worked
// without the timer, when a task put off comes back, a number for a daily.

import { Minus, Play, Plus } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { dayName, length, needsText, readLength, time } from '../format';
import type { DailyProgress, Objection, Row } from '../types';
import { edit, say, undo } from './actions';
import { IconButton, Options, Popover, Segments } from './parts';
import { preference } from './preferences';

type Named = Pick<Row, 'id' | 'title'>;

export const breakSeconds = () => preference('focus.break', 5) * 60;

/** When something is, as a sentence says it: "tomorrow at 09:00". */
export function atTime(ms: number): string {
  const at = new Date(ms);
  const day = dayName(at);
  const said = ['Today', 'Tomorrow', 'Yesterday'].includes(day) ? day.toLowerCase() : day;
  return said === 'today' ? `at ${time(at)}` : `${said} at ${time(at)}`;
}

export function objectionText(reason: Objection): string {
  switch (reason.kind) {
    case 'startsLater':
      return `Starts ${atTime(reason.atMs)}`;
    case 'conditions':
      return needsText(reason.needs);
    case 'time':
      return `Needs at least ${length(reason.seconds)}`;
    case 'needsEstimate':
      return 'Needs an estimate, to know that it fits';
    case 'expired':
      return 'The time you have has run out';
    case 'dailyNotScheduled':
      return 'This daily isn’t for today';
    case 'dailyMet':
      return 'This daily is done for today';
    default:
      return 'This task can’t be worked on now';
  }
}

interface Begun {
  queued?: boolean;
  seconds?: number | null;
  objections?: Objection[];
}

/** Starts a block, or a timer with no length. Answers what rules it out. */
export async function begin(
  task: Named,
  seconds: number | null,
  anyway = false,
): Promise<Objection[] | null> {
  const begun = await edit<Begun>('focus.begin', {
    id: task.id,
    seconds,
    breakSeconds: breakSeconds(),
    anyway,
  });
  if (!begun) return null;
  if (begun.objections) return begun.objections;
  say({
    text: begun.queued
      ? 'Queued after the running task'
      : begun.seconds
        ? `${length(begun.seconds)} on “${task.title}”`
        : `Timer started on “${task.title}”`,
  });
  return null;
}

/** Lengths to press, with a box for any other. */
function Lengths(props: {
  label: string;
  options: number[];
  value: number | null;
  onChange: (seconds: number | null) => void;
  onEnter: () => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState('');
  const pressed = typed ? null : props.value;
  return (
    <>
      <div class="segments lengths" role="group" aria-label={props.label}>
        {props.options.map((seconds) => (
          <button
            key={seconds}
            type="button"
            aria-pressed={pressed === seconds}
            onClick={() => {
              setTyped('');
              props.onChange(seconds);
            }}
          >
            {length(seconds)}
          </button>
        ))}
      </div>
      <div class="line">
        <label for={id}>Another length</label>
        <input
          id={id}
          type="text"
          class="field"
          placeholder="1h 20m"
          value={typed}
          onInput={(event) => {
            setTyped(event.currentTarget.value);
            props.onChange(readLength(event.currentTarget.value));
          }}
          onKeyDown={(event) => event.key === 'Enter' && props.onEnter()}
        />
      </div>
    </>
  );
}

interface PanelProps {
  anchor: HTMLElement;
  row: Named;
  onClose: () => void;
}

const PRESETS = [15, 25, 45, 60].map((minutes) => minutes * 60);

/** Chooses a block's length, or none, and starts it. */
export function StartPanel(props: PanelProps & { suggested?: number | null }) {
  const suggested = props.suggested && props.suggested >= 60 ? props.suggested : 25 * 60;
  const [seconds, setSeconds] = useState<number | null>(suggested);
  const [refused, setRefused] = useState<{ why: Objection[]; seconds: number | null } | null>(null);
  const options = [...new Set([...PRESETS, suggested])].sort((a, b) => a - b);
  const start = async (length: number | null) => {
    const why = await begin(props.row, length);
    if (why) setRefused({ why, seconds: length });
    else props.onClose();
  };
  return (
    <Popover anchor={props.anchor} label={`Focus on ${props.row.title}`} onClose={props.onClose}>
      <div class="panel">
        <h2>{props.row.title}</h2>
        {refused ? (
          <>
            <ul class="reasons">
              {refused.why.map((reason) => (
                <li key={reason.kind}>{objectionText(reason)}</li>
              ))}
            </ul>
            <div class="buttons">
              <button type="button" class="button" onClick={props.onClose}>
                Cancel
              </button>
              <button
                type="button"
                class="button primary"
                onClick={() => {
                  props.onClose();
                  void begin(props.row, refused.seconds, true);
                }}
              >
                Start anyway
              </button>
            </div>
          </>
        ) : (
          <>
            <Lengths
              label="Length of the block"
              options={options}
              value={seconds}
              onChange={setSeconds}
              onEnter={() => seconds && void start(seconds)}
            />
            <div class="buttons">
              <button type="button" class="button" onClick={() => void start(null)}>
                Timer, no end
              </button>
              <button
                type="button"
                class="button primary"
                disabled={!seconds}
                onClick={() => void start(seconds)}
              >
                <Play size={14} aria-hidden="true" />
                {seconds ? `Start ${length(seconds)}` : 'Start'}
              </button>
            </div>
          </>
        )}
      </div>
    </Popover>
  );
}

/** Time worked that no timer saw. */
export function LogTimePanel(props: PanelProps) {
  const [seconds, setSeconds] = useState<number | null>(30 * 60);
  const log = async () => {
    if (!seconds) return;
    props.onClose();
    if ((await edit('task.logTime', { id: props.row.id, seconds })) === undefined) return;
    say({ text: `Logged ${length(seconds)} on “${props.row.title}”`, undo: () => void undo() });
  };
  return (
    <Popover anchor={props.anchor} label={`Time worked on ${props.row.title}`} onClose={props.onClose}>
      <div class="panel">
        <h2>Time worked</h2>
        <Lengths
          label="Time worked"
          options={[5, 15, 30, 60, 120].map((minutes) => minutes * 60)}
          value={seconds}
          onChange={setSeconds}
          onEnter={() => void log()}
        />
        <div class="buttons">
          <button type="button" class="button" onClick={props.onClose}>
            Cancel
          </button>
          <button type="button" class="button primary" disabled={!seconds} onClick={() => void log()}>
            {seconds ? `Log ${length(seconds)}` : 'Log'}
          </button>
        </div>
      </div>
    </Popover>
  );
}

const PUT_OFF = [
  { value: 'hour', label: 'In an hour' },
  { value: 'afternoon', label: 'This afternoon' },
  { value: 'tomorrow', label: 'Tomorrow morning' },
  { value: 'nextWeek', label: 'Next week' },
];

interface PutOff {
  atMs?: number;
  steps?: number;
  clash?: { nextTurnMs: number };
}

/** When a task put off comes back. One that repeats and would land on its
 * own next turn asks what should happen to this one. */
export function PutOffPanel(props: PanelProps) {
  const [clash, setClash] = useState<{ to: string; nextTurnMs: number } | null>(null);
  const picked = useRef(false);
  const put = async (to: string, answer?: 'move' | 'keepBoth') => {
    const done = await edit<PutOff>('task.defer', { id: props.row.id, to, clash: answer });
    if (done?.clash) {
      setClash({ to, nextTurnMs: done.clash.nextTurnMs });
      return;
    }
    props.onClose();
    if (!done?.atMs) return;
    say({
      text: `“${props.row.title}” comes back ${atTime(done.atMs)}`,
      undo: () =>
        void (async () => {
          for (let step = 0; step < (done.steps ?? 1); step += 1) await undo();
        })(),
    });
  };
  if (!clash) {
    return (
      <Options
        anchor={props.anchor}
        label={`Put off ${props.row.title} until`}
        options={PUT_OFF}
        onPick={(option) => {
          picked.current = true;
          void put(option.value);
        }}
        // Called before a pick as well, which has an answer to wait for.
        onClose={() => queueMicrotask(() => picked.current || props.onClose())}
      />
    );
  }
  return (
    <Dialog title="It comes round again by then" onClose={props.onClose}>
      <p>
        “{props.row.title}” repeats, and its next turn is {atTime(clash.nextTurnMs)}. Moving this
        one skips that turn. Keeping both leaves the repeat alone and puts off a copy.
      </p>
      <div class="buttons">
        <button type="button" class="button" onClick={props.onClose}>
          Cancel
        </button>
        <button type="button" class="button" onClick={() => void put(clash.to, 'keepBoth')}>
          Keep both
        </button>
        <button type="button" class="button primary" onClick={() => void put(clash.to, 'move')}>
          Move it
        </button>
      </div>
    </Dialog>
  );
}

/** A dialog with whatever it needs in it. */
export function Dialog(props: {
  title: string;
  onClose: () => void;
  children: ComponentChildren;
}) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    box.current?.showModal();
  }, []);
  return (
    <dialog ref={box} class="ask" aria-label={props.title} onClose={props.onClose}>
      <h2>{props.title}</h2>
      {props.children}
    </dialog>
  );
}

/** A number for a daily that counts pages, words and the like. */
export function MetricPanel(props: PanelProps & { progress: DailyProgress }) {
  const { progress } = props;
  const id = useId();
  const unit = progress.metricUnit ?? '';
  const [total, setTotal] = useState(false);
  const [typed, setTyped] = useState('');
  const value = typed.trim() === '' ? NaN : Number(typed.replace(',', '.'));
  const record = async () => {
    if (!Number.isFinite(value)) return;
    props.onClose();
    const args = total ? { value } : { delta: value };
    if ((await edit('daily.record', { dailyId: progress.dailyId, ...args })) === undefined) return;
    say({ text: `Recorded ${value} ${unit}`, undo: () => void undo() });
  };
  const step = (by: number) => setTyped(String(Math.max(0, (Number.isFinite(value) ? value : 0) + by)));
  return (
    <Popover anchor={props.anchor} label={`Record ${unit} for ${props.row.title}`} onClose={props.onClose}>
      <div class="panel">
        <h2>{props.row.title}</h2>
        <Segments
          label="What the number is"
          value={total ? 'total' : 'more'}
          options={[
            { value: 'more', label: 'Done just now' },
            { value: 'total', label: 'Total so far' },
          ]}
          onChange={(next) => setTotal(next === 'total')}
        />
        {total && progress.latestMetric !== null ? (
          <p class="quiet">Last recorded: {progress.latestMetric}</p>
        ) : null}
        <label for={id}>{unit.charAt(0).toUpperCase() + unit.slice(1)}</label>
        <div class="together">
          <IconButton icon={Minus} label="One less" onClick={() => step(-1)} />
          <input
            id={id}
            data-first
            type="text"
            inputMode="decimal"
            class="field"
            value={typed}
            onInput={(event) => setTyped(event.currentTarget.value)}
            onKeyDown={(event) => event.key === 'Enter' && void record()}
          />
          <IconButton icon={Plus} label="One more" onClick={() => step(1)} />
        </div>
        <div class="buttons">
          <button type="button" class="button" onClick={props.onClose}>
            Cancel
          </button>
          <button
            type="button"
            class="button primary"
            disabled={!Number.isFinite(value)}
            onClick={() => void record()}
          >
            Record
          </button>
        </div>
      </div>
    </Popover>
  );
}
