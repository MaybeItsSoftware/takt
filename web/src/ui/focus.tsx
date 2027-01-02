// Focus: the block in hand and how it went, then what to do next, ranked for
// where you are and how long you have.

import {
  ArrowDown,
  ArrowUp,
  Check,
  ListEnd,
  Minus,
  Pause,
  Pin,
  PinOff,
  Play,
  Plus,
  Square,
} from 'lucide-preact';
import { useEffect, useId, useState } from 'preact/hooks';
import { useView } from '../client';
import { clock, length, readTime, reasonText, time } from '../format';
import type { FocusDay, Timer } from '../types';
import { edit, say, undo } from './actions';
import { useAlarm } from './alarm';
import { Problem } from './app';
import { askPermission, notify, usePermission } from './notify';
import { Dialog, objectionText, StartPanel } from './panels';
import { Dropdown, IconButton, Popover, Segments, Switch, type MenuItem } from './parts';
import { preference, usePreference } from './preferences';
import { go, openTask } from './router';
import { TaskRow } from './row';
import { Group, Setting } from './settings-parts';

/** The time now, moved on every `every` ms while there is something to move. */
export function useNow(every: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(timer);
  }, [every]);
  return now;
}

const isTicking = (timer: Timer) => !timer.paused && !timer.onBreak && timer.taskId !== null;

const elapsedAt = (timer: Timer, now: number) =>
  timer.elapsedSeconds + (isTicking(timer) ? Math.max(0, Math.floor((now - timer.asOfMs) / 1000)) : 0);

const handle = (timer: Timer) => ({ sessionId: timer.sessionId, blockId: timer.blockId });

// How a block went

interface Asking {
  timer: { sessionId: string; blockId: string | null };
  taskId: string | null;
  title: string;
  seconds: number;
  wasPaused: boolean;
  timeIsUp: boolean;
  breakSeconds: number;
  pointsToday: number;
  complete: boolean;
}

let asking: Asking | null = null;
const watchers = new Set<() => void>();
const ask = (next: Asking | null) => {
  asking = next;
  watchers.forEach((watcher) => watcher());
};

type Then = 'done' | 'keep' | 'break';

async function finish(
  held: Pick<Asking, 'timer' | 'seconds' | 'title' | 'breakSeconds'>,
  then: Then,
  multiplier: number | null,
  note = '',
): Promise<void> {
  const done = await edit<{ outcome: string; points: number | null }>('focus.finish', {
    timer: held.timer,
    seconds: held.seconds,
    multiplier,
    note,
    then,
  });
  if (!done) return;
  const points = done.points === null ? '' : `, ${points1(done.points)}`;
  say({
    text:
      then === 'break'
        ? `Logged ${length(held.seconds)}${points}. ${length(held.breakSeconds)} off.`
        : done.outcome === 'taskCompleted'
          ? `Completed “${held.title}”${points}`
          : `Logged ${length(held.seconds)} on “${held.title}”${points}`,
    undo: () => void undo(),
  });
}

const points1 = (points: number) => {
  const shown = Math.round(points * 10) / 10;
  return `${shown} ${shown === 1 ? 'point' : 'points'}`;
};

/** Stops the clock and asks how the block went, or, with points off and time
 * still on it, only logs it, as the Mac does. */
export async function finishBlock(timer: Timer, complete: boolean, auto = false): Promise<void> {
  const held = await edit<Omit<Asking, 'timer' | 'title' | 'complete' | 'taskId'> | null>(
    'focus.hold',
    { timer: handle(timer), auto },
  );
  if (!held) return;
  const block = { ...held, timer: handle(timer), taskId: timer.taskId, title: timer.title ?? 'Focus block' };
  if (!preference('focus.points', false) && !held.timeIsUp) {
    await finish(block, complete ? 'done' : 'keep', null);
    return;
  }
  ask({ ...block, complete });
}

function HowDidItGo(props: { block: Asking }) {
  const { block } = props;
  const scores = preference('focus.points', false);
  const [tenths, setTenths] = useState(10);
  const [note, setNote] = useState('');
  const noteId = useId();
  const points = (block.seconds / 60) * (tenths / 10);
  const answer = (then: Then, multiplier = tenths / 10) => {
    ask(null);
    void finish(block, then, scores ? multiplier : null, note);
  };
  const keepWorking = () => {
    // Closed by an answer, not by Escape.
    if (asking !== block) return;
    ask(null);
    if (!block.wasPaused) void edit('focus.resume', block.timer);
  };
  const turn = (by: number) => setTenths((now) => Math.max(0, Math.min(50, now + by)));
  const last: Then = block.timeIsUp ? 'break' : block.complete ? 'done' : 'keep';
  const choices: { then: Then; label: string }[] = (
    [
      { then: 'keep', label: 'Log and keep' },
      { then: 'done', label: 'Complete task' },
      { then: 'break', label: `${length(block.breakSeconds)} break` },
    ] as const
  ).filter(({ then }) => (then === 'break' ? block.timeIsUp : true));
  choices.sort((a, b) => Number(a.then === last) - Number(b.then === last));
  return (
    <Dialog
      title={block.timeIsUp ? `Time’s up on “${block.title}”` : block.title}
      onClose={keepWorking}
    >
      <p>{length(Math.max(60, block.seconds))} worked</p>
      {scores ? (
        <div class="score">
          <div
            class="dial"
            role="spinbutton"
            tabIndex={0}
            aria-label="How it went"
            aria-valuenow={tenths / 10}
            aria-valuemin={0}
            aria-valuemax={5}
            onKeyDown={(event) => {
              const by = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
              if (!by) return;
              event.preventDefault();
              turn(by);
            }}
          >
            <IconButton icon={Minus} label="Less" disabled={tenths === 0} onClick={() => turn(-1)} />
            <output class="mono">×{(tenths / 10).toFixed(1)}</output>
            <IconButton icon={Plus} label="More" disabled={tenths === 50} onClick={() => turn(1)} />
          </div>
          <dl>
            <div>
              <dt>This block</dt>
              <dd class="mono">{points.toFixed(1)}</dd>
            </div>
            <div>
              <dt>Today</dt>
              <dd class="mono">{(block.pointsToday + points).toFixed(1)}</dd>
            </div>
          </dl>
        </div>
      ) : null}
      <label for={noteId}>Note</label>
      <input
        id={noteId}
        type="text"
        class="field"
        placeholder="Added to the task’s notes"
        value={note}
        onInput={(event) => setNote(event.currentTarget.value)}
      />
      <div class="buttons wrap">
        <button type="button" class="button" onClick={keepWorking}>
          Keep working
        </button>
        {scores ? (
          <button type="button" class="button" onClick={() => answer(last, 0)}>
            Doesn’t count
          </button>
        ) : null}
        {choices.map(({ then, label }) => (
          <button
            key={then}
            type="button"
            class={then === last ? 'button primary' : 'button'}
            onClick={() => answer(then)}
          >
            {label}
          </button>
        ))}
      </div>
    </Dialog>
  );
}

/** Two notes, so the end of a block is heard from across the room. */
function chime(): void {
  try {
    const audio = new AudioContext();
    [660, 880].forEach((pitch, at) => {
      const tone = audio.createOscillator();
      const loud = audio.createGain();
      const from = audio.currentTime + at * 0.22;
      tone.frequency.value = pitch;
      loud.gain.setValueAtTime(0.0001, from);
      loud.gain.exponentialRampToValueAtTime(0.2, from + 0.02);
      loud.gain.exponentialRampToValueAtTime(0.0001, from + 0.5);
      tone.connect(loud).connect(audio.destination);
      tone.start(from);
      tone.stop(from + 0.5);
    });
    setTimeout(() => void audio.close(), 1500);
  } catch {
    // No sound here, or none allowed yet.
  }
}

async function alertOnce(id: string, title: string, body: string): Promise<void> {
  if (preference('focus.notify', true)) {
    await notify({ id, title, body, onOpen: () => go({ at: 'focus' }) });
  }
  if (preference('focus.sound', true)) chime();
}

/** What keeps time whichever screen is open: the clock in the tab's title,
 * the alert and the question at a block's end, and the one at a break's. */
export function FocusWatch(props: { title: string }) {
  const { data: timer } = useView<Timer | null>('view.timer');
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
  // A block left paused on another day is settled once the account's news is in.
  useEffect(() => {
    void edit<string | null>('focus.settle').then((how) => {
      if (!how) return;
      say({
        text:
          how === 'logged'
            ? 'Closed the block left paused on an earlier day and logged its time'
            : 'Ended the block left paused on an earlier day',
      });
    });
  }, []);

  const ticking = timer ? isTicking(timer) : false;
  const now = useNow(ticking || timer?.onBreak ? 1000 : 60_000);
  const ends =
    timer && ticking && !timer.openEnded
      ? timer.asOfMs + (timer.workSeconds - timer.elapsedSeconds) * 1000
      : null;
  useAlarm(ends, () => {
    if (!timer) return;
    void alertOnce(`focus.${timer.blockId}.end`, 'Focus block finished', timer.title ?? '');
    void finishBlock(timer, false, true);
  });
  // One over before this page opened isn't news.
  const rests = timer?.onBreak && timer.breakEndsAtMs ? timer.breakEndsAtMs : null;
  useAlarm(rests !== null && rests > timer!.asOfMs ? rests : null, () => {
    void alertOnce(`focus.${timer!.blockId}.rested`, 'Break over', timer!.title ?? '');
    say({ text: 'Break over' });
  });

  // Finished or moved on from somewhere else: there is nothing left to ask.
  const gone =
    asking !== null &&
    timer !== null &&
    (timer.sessionId !== asking.timer.sessionId || timer.blockId !== asking.timer.blockId);
  useEffect(() => {
    if (gone) ask(null);
  }, [gone]);

  const shown = timer?.taskId
    ? timer.onBreak
      ? rests !== null && rests > now
        ? `${clock(Math.ceil((rests - now) / 1000))} break`
        : 'Break over'
      : ticking
        ? clock(elapsedAt(timer, now))
        : null
    : null;
  useEffect(() => {
    const name = props.title ? `${props.title} - Takt` : 'Takt';
    document.title = shown ? `${shown} - ${name}` : name;
  }, [shown, props.title]);
  return asking && !gone ? <HowDidItGo key={asking.timer.blockId} block={asking} /> : null;
}

/** The block in hand: its clock and what can be done with it. */
export function Running(props: { timer: Timer; large?: boolean }) {
  const { timer } = props;
  const ticking = isTicking(timer);
  const now = useNow(ticking || timer.onBreak ? 1000 : 30_000);
  const [busy, setBusy] = useState(false);
  const elapsed = elapsedAt(timer, now);
  const press = async (method: string) => {
    setBusy(true);
    await edit(method, handle(timer));
    setBusy(false);
  };
  const over = async (complete: boolean) => {
    setBusy(true);
    await finishBlock(timer, complete);
    setBusy(false);
  };
  const left = timer.breakEndsAtMs === null ? 0 : Math.max(0, Math.ceil((timer.breakEndsAtMs - now) / 1000));
  const state = timer.onBreak
    ? left > 0
      ? 'left of the break'
      : 'The break is over'
    : timer.openEnded
      ? timer.paused ? 'paused' : 'so far'
      : timer.paused
        ? `paused, of ${length(timer.workSeconds)}`
        : `of ${length(timer.workSeconds)}`;
  const button = (
    label: string,
    Icon: typeof Play,
    onClick: () => void,
    primary = false,
  ) => (
    <button
      type="button"
      class={primary ? 'button primary' : 'button'}
      disabled={busy}
      onClick={onClick}
    >
      <Icon size={14} aria-hidden="true" />
      {label}
    </button>
  );
  return (
    <section
      class={props.large ? 'running large' : 'running'}
      data-task={timer.taskId ?? undefined}
      aria-label="Timer"
    >
      {timer.taskId ? (
        <button type="button" class="running-title" onClick={() => openTask(timer.taskId!)}>
          {timer.title ?? 'Focus block'}
        </button>
      ) : (
        <span class="running-title">Nothing in the queue can be worked on now</span>
      )}
      {timer.taskId ? (
        <span class="running-clock">
          {timer.onBreak && left === 0 ? null : (
            <span
              class={
                !timer.onBreak && !timer.openEnded && elapsed > timer.workSeconds
                  ? 'clock over'
                  : 'clock'
              }
            >
              {clock(timer.onBreak ? left : elapsed)}
            </span>
          )}{' '}
          {state}
          {timer.queued > 0 && !props.large ? ` · ${timer.queued} queued` : null}
        </span>
      ) : null}
      {props.large && timer.taskId && !timer.openEnded && !timer.onBreak ? (
        <progress
          class="block-progress"
          max={timer.workSeconds}
          value={Math.min(elapsed, timer.workSeconds)}
          aria-label="Of the block"
        />
      ) : null}
      <span class="running-controls">
        {timer.taskId
          ? timer.onBreak
            ? button('Back to work', Play, () => void press('focus.resume'), true)
            : timer.paused
              ? button('Resume', Play, () => void press('focus.resume'))
              : button('Pause', Pause, () => void press('focus.pause'))
          : null}
        {button('End session', Square, () => void press('focus.stop'))}
        {timer.taskId && !timer.onBreak ? (
          <>
            {button(
              timer.queued > 0 ? 'Log, start the next' : 'Log and keep',
              ListEnd,
              () => void over(false),
            )}
            {button('Done', Check, () => void over(true), true)}
          </>
        ) : null}
      </span>
    </section>
  );
}

export function FocusView(props: { selected: string | null }) {
  // Read again each minute: a start comes round, and the time you have runs out.
  const minute = Math.floor(useNow(30_000) / 30_000);
  const { data, error } = useView<FocusDay>('view.focus', null, minute);
  const [starting, setStarting] = useState<{
    anchor: HTMLElement;
    row: FocusDay['ladder'][number] | FocusDay['blocked'][number];
  } | null>(null);
  const [showBlocked, setShowBlocked] = useState(false);
  const [all, setAll] = useState(false);
  const [scores] = usePreference('focus.points', false);
  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  const { timer } = data;
  const queued = new Set(timer?.queue.map((item) => item.id));
  const ladder = data.ladder.filter((row) => !queued.has(row.id));
  const shown = all ? ladder : ladder.slice(0, 12);
  const order = (row: FocusDay['ladder'][number], at: number): MenuItem[] => [
    ...(at > 0
      ? [
          {
            label: 'Move up',
            icon: ArrowUp,
            onPick: () => void edit('focus.pin', { id: row.id, by: -1 }),
          },
          {
            label: 'Move to the top',
            icon: Pin,
            onPick: () => void edit('focus.pin', { id: row.id, by: -at }),
          },
        ]
      : []),
    ...(at < ladder.length - 1
      ? [
          {
            label: 'Move down',
            icon: ArrowDown,
            onPick: () => void edit('focus.pin', { id: row.id, by: 1 }),
          },
        ]
      : []),
    ...(row.pinned
      ? [
          {
            label: 'Let the ranking place it',
            icon: PinOff,
            onPick: () => void edit('focus.unpin', { id: row.id }),
          },
        ]
      : []),
  ];
  return (
    <div class="page">
      {timer ? <Running timer={timer} large /> : null}
      {timer && timer.queue.length > 0 ? (
        <section aria-label="Queue">
          <div class="section-head">
            <h2>Next in this session</h2>
            <span class="count">{timer.queue.length}</span>
          </div>
          <ol class="rows queue">
            {timer.queue.map((item) => (
              <li key={item.id}>
                <button type="button" class="row-open" onClick={() => openTask(item.id)}>
                  <span class="row-title">{item.title}</span>
                  <span class="facts">
                    <span class="mono">
                      {item.openEnded
                        ? 'Timer'
                        : item.plannedSeconds
                          ? length(item.plannedSeconds)
                          : null}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ol>
        </section>
      ) : null}
      <Where context={data.context} />
      <section>
        <div class="section-head">
          <h2>Up next</h2>
          <span class="count">{ladder.length}</span>
          {scores ? (
            <span class="section-more mono">{points1(data.points.today)} today</span>
          ) : null}
          {data.pinned ? (
            <button
              type="button"
              class="button small"
              onClick={() =>
                void edit('focus.resetOrder').then((done) => {
                  if (done !== undefined) say({ text: 'Back to the ranking', undo: () => void undo() });
                })
              }
            >
              Reset the order
            </button>
          ) : null}
        </div>
        {ladder.length === 0 ? (
          <p class="empty">Nothing to work on here and now.</p>
        ) : (
          <div class="rows">
            {shown.map((row, at) => (
              <TaskRow
                key={row.id}
                row={row}
                list
                lead={
                  row.reason === 'condition' && row.met.length > 0
                    ? `${row.met.flatMap((need) => need.names).join(' + ')} now`
                    : reasonText(row.reason, row.explanation)
                }
                logged={row.loggedSeconds || undefined}
                selected={row.id === props.selected}
                more={order(row, at)}
                onStart={(anchor) => setStarting({ anchor, row })}
              />
            ))}
          </div>
        )}
        {ladder.length > shown.length ? (
          <div class="foot">
            <button type="button" class="button small" onClick={() => setAll(true)}>
              Show {ladder.length - shown.length} more
            </button>
          </div>
        ) : null}
      </section>
      {data.blocked.length > 0 ? (
        <section>
          <div class="section-head">
            <h2>Not now</h2>
            <button
              type="button"
              class="button small"
              aria-expanded={showBlocked}
              onClick={() => setShowBlocked(!showBlocked)}
            >
              {showBlocked ? 'Hide' : `Show ${data.blocked.length}`}
            </button>
          </div>
          {showBlocked ? (
            <div class="rows">
              {data.blocked.map((row) => (
                <TaskRow
                  key={row.id}
                  row={row}
                  list
                  lead={row.objections.map(objectionText).join('. ')}
                  selected={row.id === props.selected}
                  onStart={(anchor) => setStarting({ anchor, row })}
                />
              ))}
            </div>
          ) : null}
        </section>
      ) : null}
      {starting ? (
        <StartPanel
          anchor={starting.anchor}
          row={starting.row}
          suggested={starting.row.suggestedSeconds}
          onClose={() => setStarting(null)}
        />
      ) : null}
    </div>
  );
}

/** Where you are, how long you have, and whether only what can be finished
 * in it will do. Shared with every device. */
function Where(props: { context: FocusDay['context'] }) {
  const { context } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const now = Date.now();
  const until = context.untilMs !== null && context.untilMs > now ? context.untilMs : null;
  return (
    <section class="where" aria-label="Where you are">
      <div class="where-line">
        <button
          type="button"
          class="button"
          aria-expanded={anchor !== null}
          onClick={(event) => setAnchor(event.currentTarget)}
        >
          {until ? `${length(until - now > 60_000 ? (until - now) / 1000 : 60)} free, until ${time(new Date(until))}` : 'Any length'}
        </button>
        <Segments
          label="What to offer"
          value={context.mode}
          options={[
            { value: 'progress', label: 'Make progress' },
            { value: 'finish', label: 'Finish something' },
          ]}
          onChange={(mode) => void edit('context.mode', { mode })}
        />
      </div>
      {context.stale ? (
        <div class="where-line">
          <span>Is this still where you are?</span>
          <button type="button" class="button small" onClick={() => void edit('context.clear')}>
            No, clear it
          </button>
        </div>
      ) : null}
      {context.suggested.length > 0 ? (
        <div class="where-line">
          <span>Last time: {context.suggested.join(', ')}</span>
          <button type="button" class="button small" onClick={() => void edit('context.restore')}>
            Use again
          </button>
        </div>
      ) : null}
      {context.sections.map((section) => (
        <div key={section.title} class="where-group">
          <h3>{section.title}</h3>
          <div class="toggles">
            {section.items.map((item) => (
              <button
                key={item.id}
                type="button"
                class="button"
                aria-pressed={item.on}
                // What kind of device this is isn't for anyone to say.
                disabled={item.device}
                title={
                  item.off
                    ? 'Off for now'
                    : item.from.length > 0
                      ? `From ${item.from.join(', ')}`
                      : undefined
                }
                onClick={() => void edit('context.switch', { id: item.id })}
              >
                {item.on ? <Check size={14} aria-hidden="true" /> : null}
                {item.name}
              </button>
            ))}
          </div>
        </div>
      ))}
      {anchor ? (
        <TimeYouHave anchor={anchor} until={until} onClose={() => setAnchor(null)} />
      ) : null}
    </section>
  );
}

function TimeYouHave(props: { anchor: HTMLElement; until: number | null; onClose: () => void }) {
  const id = useId();
  const [typed, setTyped] = useState('');
  const at = readTime(typed);
  const set = (atMs: number | null) => {
    props.onClose();
    void edit('context.until', { atMs });
  };
  const untilTyped = () => {
    if (!at) return;
    const end = new Date();
    end.setHours(at.hours, at.minutes, 0, 0);
    // A time already past means that time tomorrow.
    if (end.getTime() <= Date.now()) end.setDate(end.getDate() + 1);
    set(end.getTime());
  };
  return (
    <Popover anchor={props.anchor} label="How long you have" onClose={props.onClose}>
      <div class="panel">
        <h2>How long you have</h2>
        <div class="segments lengths" role="group" aria-label="How long you have">
          {[15, 30, 60, 120].map((minutes) => (
            <button key={minutes} type="button" onClick={() => set(Date.now() + minutes * 60_000)}>
              {length(minutes * 60)}
            </button>
          ))}
        </div>
        <div class="line">
          <label for={id}>Until</label>
          <input
            id={id}
            type="text"
            class="field"
            placeholder="14:30"
            value={typed}
            onInput={(event) => setTyped(event.currentTarget.value)}
            onKeyDown={(event) => event.key === 'Enter' && untilTyped()}
          />
        </div>
        <div class="buttons">
          <button type="button" class="button" disabled={props.until === null} onClick={() => set(null)}>
            Any length
          </button>
          <button type="button" class="button primary" disabled={!at} onClick={untilTyped}>
            Set
          </button>
        </div>
      </div>
    </Popover>
  );
}

const BREAKS = [5, 10, 15, 20, 30];

/** Settings › Focus. */
export function FocusSettings() {
  const [scores, setScores] = usePreference('focus.points', false);
  const [alerts, setAlerts] = usePreference('focus.notify', true);
  const [sound, setSound] = usePreference('focus.sound', true);
  const [rest, setRest] = usePreference('focus.break', 5);
  const allowed = usePermission();
  return (
    <>
      <Group>
        <Setting label="Break after a block">
          <Dropdown
            label="Break after a block"
            value={String(rest)}
            options={BREAKS.map((minutes) => ({ value: String(minutes), label: `${minutes} minutes` }))}
            onChange={(value) => setRest(Number(value))}
          />
        </Setting>
        <Switch label="Rate each block, for focus points" on={scores} onChange={setScores} />
      </Group>
      <Group title="When a block or a break ends">
        <Switch label="Play a sound" on={sound} onChange={setSound} />
        <Switch label="Show a notification" on={alerts} onChange={setAlerts} />
        {alerts && allowed === 'default' ? (
          <button type="button" class="button" onClick={() => void askPermission()}>
            Allow notifications
          </button>
        ) : null}
        {alerts && allowed === 'denied' ? (
          <p class="quiet">Notifications from Takt are blocked in this browser’s settings.</p>
        ) : null}
      </Group>
    </>
  );
}
