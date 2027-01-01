// What was done: a day hour by hour, the days of a period side by side, and
// what was finished.

import { ChevronLeft, ChevronRight } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import { dayName, daysAway, length, time } from '../format';
import type { FinishedDay, FinishedRow, ReviewDay, ReviewProgress } from '../types';
import { Problem } from './app';
import { useNow } from './focus';
import { Calendar, IconButton, Popover, Segments } from './parts';
import { usePreference } from './preferences';
import { openTask } from './router';
import { TaskRow } from './row';

type Page = 'day' | 'progress' | 'finished';

export function ReviewView(props: { selected: string | null }) {
  const [page, setPage] = usePreference<Page>('review', 'day');
  return (
    <div class="page review">
      <div class="review-head">
        <Segments
          label="Review"
          value={page}
          options={[
            { value: 'day', label: 'Day' },
            { value: 'progress', label: 'Progress' },
            { value: 'finished', label: 'Finished' },
          ]}
          onChange={setPage}
        />
      </div>
      {page === 'day' ? (
        <DayPage selected={props.selected} />
      ) : page === 'progress' ? (
        <ProgressPage />
      ) : (
        <FinishedPage selected={props.selected} />
      )}
    </div>
  );
}

function Stats(props: { of: { name: string; value: string }[] }) {
  return (
    <dl class="stats">
      {props.of.map(({ name, value }) => (
        <div key={name}>
          <dt>{name}</dt>
          <dd class="mono">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

const points = (value: number) => String(Math.round(value * 10) / 10);

/** How tall an hour is drawn. */
const HOUR = 56;

function DayPage(props: { selected: string | null }) {
  const minute = Math.floor(useNow(30_000) / 30_000);
  const [day, setDay] = useState(() => new Date());
  const [picking, setPicking] = useState<HTMLElement | null>(null);
  const [scores] = usePreference('focus.points', false);
  const away = daysAway(day);
  // Noon, so a clock change can't put it in the day beside.
  const atMs = new Date(day.getFullYear(), day.getMonth(), day.getDate(), 12).getTime();
  const { data, error } = useView<ReviewDay>('view.review.day', { atMs }, away === 0 ? minute : 0);
  const step = (by: number) =>
    setDay(new Date(day.getFullYear(), day.getMonth(), day.getDate() + by));
  return (
    <>
      <div class="day-head">
        <IconButton icon={ChevronLeft} label="The day before" onClick={() => step(-1)} />
        <button
          type="button"
          class="button"
          aria-haspopup="dialog"
          onClick={(event) => setPicking(event.currentTarget)}
        >
          {dayName(day)}
        </button>
        <IconButton
          icon={ChevronRight}
          label="The day after"
          disabled={away >= 0}
          onClick={() => step(1)}
        />
        {away === 0 ? null : (
          <button type="button" class="button small" onClick={() => setDay(new Date())}>
            Today
          </button>
        )}
      </div>
      {picking ? (
        <Popover anchor={picking} label="Choose a day" onClose={() => setPicking(null)}>
          <Calendar
            value={day}
            onPick={(picked) => {
              setPicking(null);
              setDay(daysAway(picked) > 0 ? new Date() : picked);
            }}
          />
        </Popover>
      ) : null}
      {error ? <Problem text={error.message} /> : null}
      {data ? (
        <>
          <Stats
            of={[
              { name: 'Focused', value: data.totalSeconds > 0 ? length(data.totalSeconds) : '0m' },
              { name: 'Blocks', value: String(data.blocks.length) },
              { name: 'Finished', value: String(data.finished.length) },
              ...(scores ? [{ name: 'Points', value: points(data.points) }] : []),
            ]}
          />
          {data.blocks.length > 0 ? (
            <div class="day-split">
              <Hours day={data} />
              <section>
                <h2>Time by task</h2>
                <ul class="by-task">
                  {data.tasks.map((task, at) => (
                    <li key={task.taskId ?? task.title}>
                      <span class={`swatch hue-${at % 6}`} aria-hidden="true" />
                      {task.taskId ? (
                        <button type="button" onClick={() => openTask(task.taskId!)}>
                          {task.title}
                        </button>
                      ) : (
                        <span>{task.title}</span>
                      )}
                      <span class="mono">{length(task.seconds)}</span>
                    </li>
                  ))}
                </ul>
              </section>
            </div>
          ) : (
            <p class="empty">No time logged {away === 0 ? 'yet today' : 'that day'}.</p>
          )}
          {data.finished.length > 0 ? (
            <Done title="Finished" rows={data.finished} selected={props.selected} />
          ) : null}
        </>
      ) : null}
    </>
  );
}

/** The day's hours with its blocks on them. */
function Hours(props: { day: ReviewDay }) {
  const { day } = props;
  const count = Math.max(1, Math.round((day.endMs - day.startMs) / 3_600_000));
  return (
    <div class="hours" style={{ height: count * HOUR }} role="list" aria-label="Blocks of the day">
      {Array.from({ length: count + 1 }, (_, at) => (
        <span key={at} class="hour" style={{ top: at * HOUR }} aria-hidden="true">
          {time(new Date(day.startMs + at * 3_600_000))}
        </span>
      ))}
      {day.blocks.map((block) => {
        const from = new Date(block.endedAtMs - block.seconds * 1000);
        const said = `${block.title}, ${time(from)} to ${
          block.live ? 'now' : time(new Date(block.endedAtMs))
        }, ${length(Math.max(60, block.seconds))}`;
        const tall = (block.minutes / 60) * HOUR;
        return (
          <div
            key={block.id}
            role="listitem"
            class="hour-lane"
            style={{
              top: (block.offsetMinutes / 60) * HOUR,
              height: Math.max(tall, 18),
              '--lanes': day.lanes,
              '--lane': block.lane,
            }}
          >
            <button
              type="button"
              class={`block hue-${(block.hue ?? 0) % 6} ${block.live ? 'live' : ''}`}
              aria-label={said}
              title={said}
              disabled={!block.taskId}
              onClick={() => block.taskId && openTask(block.taskId)}
            >
              <span>{block.title}</span>
              {tall >= 38 ? <span class="mono">{length(Math.max(60, block.seconds))}</span> : null}
            </button>
          </div>
        );
      })}
    </div>
  );
}

const SPANS = ['7', '30', '90'] as const;

function ProgressPage() {
  const [span, setSpan] = usePreference<(typeof SPANS)[number]>('review.days', '7');
  const [scores] = usePreference('focus.points', false);
  const { data, error } = useView<ReviewProgress>('view.review.progress', { days: Number(span) });
  return (
    <>
      <div class="day-head">
        <Segments
          label="Period"
          value={span}
          options={SPANS.map((days) => ({ value: days, label: `${days} days` }))}
          onChange={setSpan}
        />
      </div>
      {error ? <Problem text={error.message} /> : null}
      {data ? (
        <>
          <Stats
            of={[
              { name: 'Focused', value: length(data.focusMinutes * 60) },
              { name: 'Finished', value: String(data.finished) },
              { name: 'Added', value: String(data.added) },
              {
                name: 'Net',
                value: `${data.added > data.finished ? '+' : ''}${data.added - data.finished}`,
              },
              ...(scores
                ? [
                    { name: 'Points, 7 days', value: points(data.pointsWeek) },
                    { name: 'Points ever', value: points(data.pointsEver) },
                  ]
                : []),
            ]}
          />
          <Bars title="Focused" days={data.days} of={[(day) => day.focusMinutes]} say={(day) => length(day.focusMinutes * 60)} />
          <Bars
            title="Finished and added"
            days={data.days}
            of={[(day) => day.finished, (day) => day.added]}
            say={(day) => `${day.finished} finished, ${day.added} added`}
            names={['Finished', 'Added']}
          />
          {data.bestDay !== null ? (
            <p class="review-note">
              Most finished: {dayName(new Date(data.days[data.bestDay].startMs))},{' '}
              {data.days[data.bestDay].finished}
            </p>
          ) : null}
        </>
      ) : null}
    </>
  );
}

type Day = ReviewProgress['days'][number];

/** A bar a day, or two side by side. The figure is read out on each, and
 * shown for the day pointed at or focused. */
function Bars(props: {
  title: string;
  days: Day[];
  of: ((day: Day) => number)[];
  say: (day: Day) => string;
  names?: string[];
}) {
  const { days } = props;
  const [at, setAt] = useState<number | null>(null);
  const most = Math.max(1, ...days.flatMap((day) => props.of.map((read) => read(day))));
  const named = (day: Day) => dayName(new Date(day.startMs));
  const every = days.length <= 7 ? 1 : days.length <= 30 ? 7 : 30;
  return (
    <section class="bars-section">
      <div class="bars-head">
        <h2>{props.title}</h2>
        {props.names?.map((name, index) => (
          <span key={name} class="legend">
            <span class={`swatch bar-${index}`} aria-hidden="true" />
            {name}
          </span>
        ))}
        <span class="bars-said" aria-hidden="true">
          {at === null ? null : `${named(days[at])}: ${props.say(days[at])}`}
        </span>
      </div>
      <div class="bars" role="list" aria-label={props.title} onMouseLeave={() => setAt(null)}>
        {days.map((day, index) => (
          <div
            key={day.startMs}
            role="listitem"
            class="bar-day"
            aria-label={`${named(day)}: ${props.say(day)}`}
            onMouseEnter={() => setAt(index)}
            onClick={() => setAt(index)}
          >
            {props.of.map((read, which) => (
              <span
                key={which}
                class={`bar-${which}`}
                style={{ height: `${(read(day) / most) * 100}%` }}
              />
            ))}
          </div>
        ))}
      </div>
      <div class="bar-names" aria-hidden="true">
        {days.map((day, index) => (
          <span key={day.startMs}>
            {(days.length - 1 - index) % every === 0
              ? new Date(day.startMs).toLocaleDateString(
                  'en-GB',
                  days.length <= 7 ? { weekday: 'short' } : { day: 'numeric', month: 'short' },
                )
              : null}
          </span>
        ))}
      </div>
    </section>
  );
}

function FinishedPage(props: { selected: string | null }) {
  const { data, error } = useView<FinishedDay[]>('view.review.done');
  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  if (data.length === 0) return <p class="empty">Nothing finished in the last five weeks.</p>;
  return (
    <>
      {data.map((day) => (
        <Done
          key={day.startMs}
          title={dayName(new Date(day.startMs))}
          rows={day.rows}
          selected={props.selected}
        />
      ))}
    </>
  );
}

function Done(props: { title: ComponentChildren; rows: FinishedRow[]; selected: string | null }) {
  return (
    <section>
      <div class="section-head">
        <h2>{props.title}</h2>
        <span class="count">{props.rows.length}</span>
      </div>
      <div class="rows">
        {props.rows.map((row) => (
          <TaskRow
            key={row.id}
            row={row}
            list
            lead={row.completedAtMs === null ? null : time(new Date(row.completedAtMs))}
            selected={row.id === props.selected}
          />
        ))}
      </div>
    </section>
  );
}
