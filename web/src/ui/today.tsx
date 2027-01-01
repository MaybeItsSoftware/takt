// The day: what is planned and due, the dailies, and what to do next, in the
// order the core ranks them.

import { SkipForward } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { length, needsText, reasonText } from '../format';
import type { DailyProgress, Today as Day, TodayRow } from '../types';
import { edit, useLingering } from './actions';
import { AddTask } from './add';
import { IconButton } from './parts';
import { TaskRow } from './row';
import { Problem } from './app';

const SECTIONS = ['day', 'dailies', 'later', 'ladder'] as const;

/** A task just ticked has left the ranking; it stays drawn where it was for a
 * moment, so the tick is seen and can be taken back. */
function withLingering(day: Day, before: Day | null, lingering: ReadonlySet<string>): Day {
  if (!before || lingering.size === 0) return day;
  const here = new Set(SECTIONS.flatMap((name) => day[name].map((row) => row.id)));
  const next = { ...day };
  for (const name of SECTIONS) {
    before[name].forEach((row, at) => {
      if (!lingering.has(row.id) || here.has(row.id)) return;
      next[name] = next[name].toSpliced(Math.min(at, next[name].length), 0, row);
    });
  }
  return next;
}

export function TodayView(props: { selected: string | null }) {
  const { data, error } = useView<Day>('view.today');
  const lingering = useLingering();
  const drawn = useRef<Day | null>(null);
  const [showRuledOut, setShowRuledOut] = useState(false);
  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  const day = withLingering(data, drawn.current, lingering);
  drawn.current = day;

  const lead = (row: TodayRow) =>
    row.needs?.length ? needsText(row.needs) : reasonText(row.reason, row.explanation);
  const rows = (of: TodayRow[]) =>
    of.map((row) => (
      <TaskRow
        key={row.id}
        row={row}
        list
        lead={lead(row)}
        planned={row.reason === 'planned'}
        selected={row.id === props.selected}
        after={row.progress ? <Progress row={row} progress={row.progress} /> : null}
      />
    ));
  const nothing = day.day.length + day.dailies.length + day.later.length + day.ladder.length === 0;
  return (
    <div class="page">
      <AddTask into={{ today: true, atTop: true }} placeholder="Add a task for today" main />
      {nothing ? <p class="empty">Nothing to do today.</p> : null}
      <Section title="Today" count={day.day.length}>
        {rows(day.day)}
      </Section>
      <Section title="Dailies" count={day.dailies.length}>
        {rows(day.dailies)}
      </Section>
      <Section title="Later" count={day.later.length}>
        {rows(day.later)}
      </Section>
      <Section title="Up next" count={day.ladder.length}>
        {rows(day.ladder)}
      </Section>
      {day.ruledOut.length > 0 ? (
        <section>
          <div class="section-head">
            <h2>Not where you are</h2>
            <button
              type="button"
              class="button small"
              aria-expanded={showRuledOut}
              onClick={() => setShowRuledOut(!showRuledOut)}
            >
              {showRuledOut ? 'Hide' : `Show ${day.ruledOut.length}`}
            </button>
          </div>
          {showRuledOut ? <div class="rows">{rows(day.ruledOut)}</div> : null}
        </section>
      ) : null}
      <Section title="Dailies done" count={day.done.length}>
        {rows(day.done.filter((row) => !lingering.has(row.id)))}
      </Section>
    </div>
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
