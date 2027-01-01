// The day: the finish time, the running timer, the plan under its reasons, the
// dailies, and what to do next, as the core ranks them.

import { Check, Pause, Play, SkipForward, Square } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { clock, length, needsText, reasonText, time } from '../format';
import type { DailyProgress, Forecast, Timer, Today as Day, TodayRow } from '../types';
import { edit, say, useLingering } from './actions';
import { AddTask } from './add';
import { IconButton } from './parts';
import { TaskRow } from './row';
import { openTask } from './router';
import { Problem } from './app';

/** The time now, moved on every `every` ms while there is something to move. */
function useNow(every: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(timer);
  }, [every]);
  return now;
}

interface Group {
  key: string;
  title: string;
  rows: TodayRow[];
}

const groups = (day: Day): Group[] => [
  ...day.sections.map((section) => ({
    key: section.kind,
    title: section.title,
    rows: section.rows,
  })),
  { key: 'dailies', title: 'Dailies', rows: day.dailies },
  { key: 'ladder', title: 'Up next', rows: day.ladder },
];

/** The order the groups are read in, for one a tick has just emptied. */
const ORDER = ['running', 'planned', 'overdue', 'dueToday', 'startsToday', 'ranked', 'dailies', 'ladder'];

/** A task just ticked has left the ranking; it stays drawn where it was for a
 * moment, so the tick is seen and can be taken back. */
function withLingering(now: Group[], before: Group[], lingering: ReadonlySet<string>): Group[] {
  if (lingering.size === 0) return now;
  const here = new Set(now.flatMap((group) => group.rows.map((row) => row.id)));
  const next = now.map((group) => ({ ...group }));
  for (const old of before) {
    old.rows.forEach((row, at) => {
      if (!lingering.has(row.id) || here.has(row.id)) return;
      let group = next.find((one) => one.key === old.key);
      if (!group) {
        group = { ...old, rows: [] };
        next.push(group);
        next.sort((a, b) => ORDER.indexOf(a.key) - ORDER.indexOf(b.key));
      }
      group.rows = group.rows.toSpliced(Math.min(at, group.rows.length), 0, row);
    });
  }
  return next;
}

async function start(row: TodayRow): Promise<void> {
  const started = await edit<{ queued: boolean }>('focus.start', { id: row.id });
  if (started) {
    say({ text: started.queued ? 'Queued after the running task' : `Timer started on “${row.title}”` });
  }
}

export function TodayView(props: { selected: string | null }) {
  // Read again each half minute: the finish time counts from now.
  const minute = Math.floor(useNow(30_000) / 30_000);
  const { data, error } = useView<Day>('view.today', null, minute);
  const lingering = useLingering();
  const drawn = useRef<Group[]>([]);
  const [showRuledOut, setShowRuledOut] = useState(false);
  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  const shown = withLingering(groups(data), drawn.current, lingering);
  drawn.current = shown;

  // The heading says why a task is here, except a start, and a date says
  // itself. Below the day, the ranking's own reason.
  const lead = (row: TodayRow) => {
    if (row.needs?.length) return needsText(row.needs);
    if (row.reason === 'startsToday') return 'Starts today';
    if (['planned', 'overdue', 'dueToday', 'running', 'daily'].includes(row.reason)) return null;
    return reasonText(row.reason === 'ranked' ? '' : row.reason, row.explanation);
  };
  const timed = data.timer?.onBreak ? null : data.timer?.taskId;
  const rows = (of: TodayRow[], startable = true) =>
    of
      .filter((row) => row.id !== timed)
      .map((row) => (
        <TaskRow
          key={row.id}
          row={row}
          list
          lead={lead(row)}
          logged={row.progress ? undefined : row.loggedSeconds}
          planned={row.reason === 'planned'}
          selected={row.id === props.selected}
          after={row.progress ? <Progress row={row} progress={row.progress} /> : null}
          onStart={startable ? () => void start(row) : undefined}
        />
      ));
  const nothing = !data.timer && shown.every((group) => group.rows.length === 0);
  return (
    <div class="page">
      {data.sections.length > 0 ? <Finish forecast={data.forecast} /> : null}
      <AddTask into={{ today: true, atTop: true }} placeholder="Add a task for today" main />
      {data.timer ? <Running timer={data.timer} /> : null}
      {nothing ? <p class="empty">Nothing planned for today.</p> : null}
      {shown.map((group) => {
        const list = rows(group.rows, group.key !== 'dailies');
        return (
          <Section key={group.key} title={group.title} count={list.length}>
            {list}
          </Section>
        );
      })}
      {data.ruledOut.length > 0 ? (
        <section>
          <div class="section-head">
            <h2>Not where you are</h2>
            <button
              type="button"
              class="button small"
              aria-expanded={showRuledOut}
              onClick={() => setShowRuledOut(!showRuledOut)}
            >
              {showRuledOut ? 'Hide' : `Show ${data.ruledOut.length}`}
            </button>
          </div>
          {showRuledOut ? <div class="rows">{rows(data.ruledOut, false)}</div> : null}
        </section>
      ) : null}
      <Section title="Dailies done" count={data.done.length}>
        {rows(
          data.done.filter((row) => !lingering.has(row.id)),
          false,
        )}
      </Section>
    </div>
  );
}

/** When the day ends if worked straight through, and what has been done of
 * what was estimated; the counts under it when opened. */
function Finish(props: { forecast: Forecast }) {
  const { estimatedSeconds: estimated, loggedSeconds: logged, finishAtMs } = props.forecast;
  const { remainingSeconds, unestimatedCount } = props.forecast;
  const left =
    estimated <= 0
      ? 'No estimates yet'
      : [
          finishAtMs === null ? 'Every estimate used up' : `${length(remainingSeconds)} left`,
          unestimatedCount > 0 ? `${unestimatedCount} unestimated` : null,
        ]
          .filter(Boolean)
          .join(' · ');
  return (
    <details class="finish">
      <summary>
        <span class={finishAtMs === null ? 'finish-by none' : 'finish-by'}>
          {finishAtMs !== null
            ? `done by ${time(new Date(finishAtMs))}`
            : estimated > 0
              ? 'All estimates spent'
              : 'No finish time'}
        </span>
        <span class="mono">
          {estimated > 0 ? `${length(logged)} of ${length(estimated)}` : `${length(logged)} logged`}
        </span>
      </summary>
      <div class="finish-more">
        <progress max={estimated || 1} value={Math.min(logged, estimated)} aria-label="Done of estimate" />
        <span>{left}</span>
      </div>
    </details>
  );
}

/** The block in hand: its clock and what can be done with it. */
function Running(props: { timer: Timer }) {
  const { timer } = props;
  const ticking = !timer.paused && !timer.onBreak && timer.taskId !== null;
  const now = useNow(ticking ? 1000 : 30_000);
  const [busy, setBusy] = useState(false);
  const elapsed = timer.elapsedSeconds + (ticking ? Math.max(0, Math.floor((now - timer.asOfMs) / 1000)) : 0);
  const press = async (method: string) => {
    setBusy(true);
    await edit(method, { sessionId: timer.sessionId, blockId: timer.blockId });
    setBusy(false);
  };
  const stopped = timer.paused || timer.onBreak;
  const state = timer.onBreak
    ? 'on a break'
    : timer.paused
      ? 'paused'
      : timer.openEnded
        ? 'so far'
        : `of ${length(timer.workSeconds)}`;
  return (
    <section class="running" data-task={timer.taskId ?? undefined} aria-label="Timer">
      {timer.taskId ? (
        <button type="button" class="running-title" onClick={() => openTask(timer.taskId!)}>
          {timer.title ?? 'Focus block'}
        </button>
      ) : (
        <span class="running-title">Waiting for the next task</span>
      )}
      {timer.taskId ? (
        <span class="running-clock">
          <span class={!timer.openEnded && elapsed > timer.workSeconds ? 'clock over' : 'clock'}>
            {clock(elapsed)}
          </span>{' '}
          {state}
          {timer.queued > 0 ? ` · ${timer.queued} queued` : null}
        </span>
      ) : null}
      <span class="running-controls">
        {timer.taskId ? (
          <button
            type="button"
            class="button"
            disabled={busy}
            onClick={() => void press(stopped ? 'focus.resume' : 'focus.pause')}
          >
            {stopped ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
            {stopped ? 'Resume' : 'Pause'}
          </button>
        ) : null}
        <button type="button" class="button" disabled={busy} onClick={() => void press('focus.stop')}>
          <Square size={14} aria-hidden="true" />
          End session
        </button>
        {timer.taskId && !timer.onBreak ? (
          <button
            type="button"
            class="button primary"
            disabled={busy}
            onClick={() => void press('focus.done')}
          >
            <Check size={14} aria-hidden="true" />
            Done
          </button>
        ) : null}
      </span>
    </section>
  );
}

function Section(props: { title: string; count: number; children: ComponentChildren }) {
  if (props.count === 0) return null;
  return (
    <section>
      <div class="section-head">
        <h2>{props.title}</h2>
        <span class="count">{props.count}</span>
      </div>
      <div class="rows">{props.children}</div>
    </section>
  );
}

const MARKS = ['not done', 'done', 'skipped'];

/** The last week as seven squares, and today's share of the target. */
export function Week(props: { recent: number[] }) {
  const week = props.recent.slice(-7);
  return (
    <span class="week" role="img" aria-label={`Last 7 days: ${week.map((day) => MARKS[day]).join(', ')}`}>
      {week.map((day, at) => (
        <span key={at} class={`week-day mark-${day}`} />
      ))}
    </span>
  );
}

function Progress(props: { row: TodayRow; progress: DailyProgress }) {
  const { row, progress } = props;
  const times = row.timesTarget !== null && row.timesTarget > 1;
  return (
    <span class="progress">
      {times ? (
        <span class="mono">
          {progress.timesDone}/{row.timesTarget}
        </span>
      ) : null}
      {progress.targetSeconds ? (
        <span class="mono">
          {length(progress.secondsLogged)}/{length(progress.targetSeconds)}
        </span>
      ) : null}
      {progress.metricTarget && progress.metricUnit ? (
        <span class="mono">
          {Math.round(progress.metricDone ?? 0)}/{Math.round(progress.metricTarget)}{' '}
          {progress.metricUnit}
        </span>
      ) : null}
      {progress.recent ? <Week recent={progress.recent} /> : null}
      {row.dailyDone ? null : (
        <IconButton
          icon={SkipForward}
          label={`Skip ${row.title} today`}
          onClick={(event) => {
            event.stopPropagation();
            void edit('daily.skip', { id: row.id });
          }}
        />
      )}
    </span>
  );
}
