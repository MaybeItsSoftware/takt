// The day: the finish time, the running timer, the plan under its reasons, the
// dailies, and what to do next, as the core ranks them.

import { ArrowDown, ArrowUp, Hash, SkipForward } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { length, needsText, reasonText, time } from '../format';
import type { DailyProgress, Forecast, Today as Day, TodayRow } from '../types';
import { edit, say, useLingering } from './actions';
import { AddTask } from './add';
import { Agenda } from './connections';
import { useDrag } from './drag';
import { Running, useNow } from './focus';
import { breakSeconds, MetricPanel } from './panels';
import { IconButton } from './parts';
import { TaskRow } from './row';
import { Problem } from './app';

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
  const started = await edit<{ queued: boolean }>('focus.start', {
    id: row.id,
    breakSeconds: breakSeconds(),
  });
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
  // Only planned tasks are in an order of their own; the rest are here for
  // their dates, and would go back to where those put them.
  const drag = useDrag(
    (id, { before }) => void edit('day.move', { id, beforeId: before }),
    (_, { zone }) => zone === 'planned',
  );
  // The dailies are in the order the Mac's Dailies panel gives them too.
  const dailies = useDrag(
    (id, { before }) => void edit('daily.place', { id, beforeId: before }),
    (_, { zone }) => zone === 'dailies',
  );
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
  const order = (id: string, of: TodayRow[]) => {
    const ids = of.filter((row) => row.reason === 'planned' && row.id !== timed).map((row) => row.id);
    const at = ids.indexOf(id);
    const shift = (by: number) => () => void edit('day.shift', { id, by });
    return [
      ...(at > 0 ? [{ label: 'Move up', icon: ArrowUp, onPick: shift(-1) }] : []),
      ...(at < ids.length - 1 ? [{ label: 'Move down', icon: ArrowDown, onPick: shift(1) }] : []),
    ];
  };
  const dailyOrder = (id: string, of: TodayRow[]) => {
    const ids = of.map((row) => row.id);
    const at = ids.indexOf(id);
    const to = (beforeId: string | null) => () => void edit('daily.place', { id, beforeId });
    return [
      ...(at > 0 ? [{ label: 'Move up', icon: ArrowUp, onPick: to(ids[at - 1]) }] : []),
      ...(at < ids.length - 1
        ? [{ label: 'Move down', icon: ArrowDown, onPick: to(ids[at + 2] ?? null) }]
        : []),
    ];
  };
  const rows = (of: TodayRow[], startable = true) =>
    of
      .filter((row) => row.id !== timed)
      .map((row) => (
        <TaskRow
          key={row.id}
          row={row}
          list
          more={
            row.reason === 'planned'
              ? order(row.id, of)
              : row.reason === 'daily' && !row.dailyDone
                ? dailyOrder(row.id, of)
                : undefined
          }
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
      {data.sections.length > 0 || data.totals.weekDone + data.totals.weekSeconds > 0 ? (
        <Finish forecast={data.forecast} totals={data.totals} />
      ) : null}
      <AddTask into={{ today: true, atTop: true }} placeholder="Add a task for today" main />
      <Agenda minute={minute} />
      {data.timer ? <Running timer={data.timer} /> : null}
      {nothing ? <p class="empty">Nothing planned for today.</p> : null}
      {shown.map((group) => {
        const list = rows(group.rows, group.key !== 'dailies');
        const sorted = { planned: drag, dailies }[group.key];
        return (
          <Section
            key={group.key}
            title={group.title}
            count={list.length}
            zone={sorted?.zone(group.key)}
          >
            {sorted
              ? list.map((row) => {
                  const id = String(row.key);
                  const title = group.rows.find((one) => one.id === id)?.title;
                  return (
                    <div
                      key={id}
                      class={[
                        sorted.dragged === id ? 'dragged' : '',
                        sorted.drop?.before === id ? 'drop-above' : '',
                        sorted.drop && !sorted.drop.before && sorted.drop.after === id ? 'drop-below' : '',
                      ].join(' ')}
                      {...sorted.item(id, title)}
                    >
                      {row}
                    </div>
                  );
                })
              : list}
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
      {drag.ghost}
      {dailies.ghost}
    </div>
  );
}

/** When the day ends if worked straight through, and what has been done of
 * what was estimated; the counts under it when opened. */
function Finish(props: { forecast: Forecast; totals: Day['totals'] }) {
  const { totals } = props;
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
        <dl class="totals">
          <div>
            <dt>Today</dt>
            <dd>{`${totals.todayDone} done, ${length(totals.todaySeconds)}`}</dd>
          </div>
          <div>
            <dt>This week</dt>
            <dd>{`${totals.weekDone} done, ${length(totals.weekSeconds)}`}</dd>
          </div>
        </dl>
      </div>
    </details>
  );
}

function Section(props: {
  title: string;
  count: number;
  /** Where its rows can be dropped (`drag.zone`). */
  zone?: object;
  children: ComponentChildren;
}) {
  if (props.count === 0) return null;
  return (
    <section>
      <div class="section-head">
        <h2>{props.title}</h2>
        <span class="count">{props.count}</span>
      </div>
      <div class="rows" {...props.zone}>
        {props.children}
      </div>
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
  const [recording, setRecording] = useState<HTMLElement | null>(null);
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
      {progress.metricUnit ? (
        <IconButton
          icon={Hash}
          label={`Record ${progress.metricUnit} for ${row.title}`}
          expanded={recording !== null}
          onClick={(event) => {
            event.stopPropagation();
            setRecording(event.currentTarget as HTMLElement);
          }}
        />
      ) : null}
      {recording ? (
        <MetricPanel
          anchor={recording}
          row={row}
          progress={progress}
          onClose={() => setRecording(null)}
        />
      ) : null}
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
