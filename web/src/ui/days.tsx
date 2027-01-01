// Days and times of day, chosen or typed.

import { CalendarDays } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { dayName, readTime, time } from '../format';
import { say } from './actions';
import { Calendar, Popover, TextField } from './parts';

/** 1 is Sunday, as the core counts; drawn Monday first. */
export const WEEKDAYS = [
  [2, 'Mon'],
  [3, 'Tue'],
  [4, 'Wed'],
  [5, 'Thu'],
  [6, 'Fri'],
  [7, 'Sat'],
  [1, 'Sun'],
] as const;

/** A day, chosen from a calendar. */
export function DayButton(props: {
  label: string;
  day: Date | null;
  onPick: (day: Date) => void;
}) {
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

export function at(day: Date, hours: number, minutes: number): number {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate(), hours, minutes).getTime();
}

/** The time of day a moment is set to, typed. */
export function TimeField(props: { value: Date; onSave: (ms: number) => void }) {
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

/** The days of the week something is on. At least one stays on. */
export function Weekdays(props: { days: number[]; onChange: (days: number[]) => void }) {
  return (
    <div class="weekdays" role="group" aria-label="Days">
      {WEEKDAYS.map(([day, name]) => {
        const on = props.days.includes(day);
        return (
          <button
            key={day}
            type="button"
            aria-pressed={on}
            onClick={() => {
              const days = on
                ? props.days.filter((other) => other !== day)
                : [...props.days, day];
              if (days.length === 0) {
                return say({ text: 'Keep at least one day.', problem: true });
              }
              props.onChange(days);
            }}
          >
            {name}
          </button>
        );
      })}
    </div>
  );
}

/** "Every day", "Weekdays", "Mon, Wed", "Every 3 days". */
export function often(days: number[], interval: number | null): string {
  if (interval && interval > 1) return `Every ${interval} days`;
  if (interval === 1 || days.length === 7 || days.length === 0) return 'Every day';
  if (days.length === 5 && !days.includes(1) && !days.includes(7)) return 'Weekdays';
  return WEEKDAYS.filter(([day]) => days.includes(day))
    .map(([, name]) => name)
    .join(', ');
}

/** A whole number, from one up; nothing for anything else. */
export function readCount(text: string, most: number): number | null {
  const count = /^\d+$/.test(text.trim()) ? Number(text) : 0;
  return count >= 1 && count <= most ? count : null;
}
