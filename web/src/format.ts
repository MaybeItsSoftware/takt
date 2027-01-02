// Dates and lengths of time, as rows say them.

/** A running clock: `4:07`, `1:02:09`. */
export function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const pad = (value: number) => String(value).padStart(2, '0');
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor(whole / 60) % 60;
  return `${hours ? `${hours}:${pad(minutes)}` : minutes}:${pad(whole % 60)}`;
}

const DAY = 86_400_000;
const locale = 'en-GB';

const atMidnight = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());

/** Whole days from today; counted on the calendar, so a clock change is a day. */
export function daysAway(date: Date, now = new Date()): number {
  return Math.round((atMidnight(date).getTime() - atMidnight(now).getTime()) / DAY);
}

export function fromDay(day: string): Date {
  const [year, month, date] = day.split('-').map(Number);
  return new Date(year, month - 1, date);
}

export function toDay(date: Date): string {
  const two = (value: number) => String(value).padStart(2, '0');
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
}

export function time(date: Date): string {
  return date.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
}

/** "Today", "Tomorrow", "Yesterday", "Friday", "18 Nov", "18 Nov 2028". */
export function dayName(date: Date, now = new Date()): string {
  const away = daysAway(date, now);
  if (away === 0) return 'Today';
  if (away === 1) return 'Tomorrow';
  if (away === -1) return 'Yesterday';
  if (away > 1 && away < 7) return date.toLocaleDateString(locale, { weekday: 'long' });
  return date.toLocaleDateString(locale, {
    day: 'numeric',
    month: 'short',
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
  });
}

export function longDay(date: Date): string {
  return date.toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' });
}

export interface Due {
  text: string;
  overdue: boolean;
}

export function due(
  task: { dueDay: string | null; dueAtMs: number | null; status: string },
  now = new Date(),
): Due | null {
  if (task.dueDay) {
    const day = fromDay(task.dueDay);
    return { text: dayName(day, now), overdue: task.status === 'open' && daysAway(day, now) < 0 };
  }
  if (task.dueAtMs === null) return null;
  const at = new Date(task.dueAtMs);
  return {
    text: `${dayName(at, now)} ${time(at)}`,
    overdue: task.status === 'open' && at.getTime() < now.getTime(),
  };
}

/** "45m", "2h", "1h 30m". */
export function length(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  const hours = Math.floor(minutes / 60);
  if (hours === 0) return `${minutes}m`;
  return minutes % 60 === 0 ? `${hours}h` : `${hours}h ${minutes % 60}m`;
}

/** Reads "45", "45m", "1h30", "1.5h" as seconds; nothing for anything else. */
export function readLength(text: string): number | null {
  const typed = text.trim().toLowerCase().replace(/\s+/g, '');
  const match = /^(?:(\d+(?:\.\d+)?)h)?(?:(\d+)(?:m|min|mins)?)?$/.exec(typed);
  if (!typed || !match || (!match[1] && !match[2])) return null;
  const minutes = Number(match[1] ?? 0) * 60 + Number(match[2] ?? 0);
  return minutes > 0 ? Math.round(minutes) * 60 : null;
}

/** Reads "9", "9:30", "0930", "9.30pm" as hours and minutes. */
export function readTime(text: string): { hours: number; minutes: number } | null {
  const match = /^(\d{1,2}?)(?:[:.]?(\d{2}))?\s*(am|pm)?$/.exec(text.trim().toLowerCase());
  if (!match) return null;
  let hours = Number(match[1]);
  const minutes = Number(match[2] ?? 0);
  if (match[3] && (hours < 1 || hours > 12)) return null;
  if (match[3]) hours = (hours % 12) + (match[3] === 'pm' ? 12 : 0);
  return hours < 24 && minutes < 60 ? { hours, minutes } : null;
}

export function priorityName(priority: number | null): string {
  switch (priority) {
    case null:
      return 'None';
    case 1:
      return 'Urgent';
    case 2:
      return 'High';
    case 3:
      return 'Medium';
    case 4:
      return 'Low';
    case -1:
      return 'Last of all';
    default:
      return `After the rest (${priority})`;
  }
}

/** Why Today has a task, where the row doesn't already show it. */
export function reasonText(reason: string, explanation: string | null): string | null {
  if (explanation) return explanation;
  switch (reason) {
    case 'running':
      return 'Being timed';
    case 'today':
      return 'In Today';
    case 'started':
    case 'startsToday':
      return 'Starts today';
    case 'deadlineRisk':
      return 'Deadline at risk';
    default:
      return null;
  }
}

/** "Needs Home or Gym, away from Uni". */
export function needsText(needs: { away: boolean; names: string[] }[]): string {
  const text = needs
    .map(({ away, names }) => `${away ? 'away from' : 'needs'} ${names.join(' or ')}`)
    .join(', ');
  return text.charAt(0).toUpperCase() + text.slice(1);
}
