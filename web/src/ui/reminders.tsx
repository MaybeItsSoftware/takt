// What is due, due today and left to tick, told while Takt is open in a tab.
// What to say, and when, is the core's.

import { useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { useAlarm } from './alarm';
import { notify } from './notify';
import { usePreference } from './preferences';
import { go, openTask } from './router';

export interface ReminderChoice {
  dueTime: boolean;
  dueToday: boolean;
  dueTodayMinute: number;
  dailiesLeft: boolean;
  dailiesLeftMinute: number;
}

/** As the phones start: nothing until it is asked for. */
export const NO_REMINDERS: ReminderChoice = {
  dueTime: false,
  dueToday: false,
  dueTodayMinute: 9 * 60,
  dailiesLeft: false,
  dailiesLeftMinute: 20 * 60,
};

interface Reminder {
  id: string;
  fireAtMs: number;
  title: string;
  body: string;
  taskId: string | null;
}

/** One that came due while the laptop slept is still worth saying. */
const LATE = 15 * 60_000;

export function Reminders() {
  const [choice] = usePreference<ReminderChoice>('reminders', NO_REMINDERS);
  return choice.dueTime || choice.dueToday || choice.dailiesLeft ? <Waiting choice={choice} /> : null;
}

function Waiting(props: { choice: ReminderChoice }) {
  // Moves on with each one told, so it is asked what comes next.
  const from = useRef(Date.now() - LATE);
  const told = useRef(new Set<string>());
  const [, advance] = useState(0);
  const { data } = useView<Reminder[]>('view.reminders', { ...props.choice, fromMs: from.current });
  const next = data?.find((one) => !told.current.has(`${one.id}.${one.fireAtMs}`));
  useAlarm(next?.fireAtMs ?? null, () => {
    if (!next) return;
    told.current.add(`${next.id}.${next.fireAtMs}`);
    void notify({
      id: `remind.${next.id}.${next.fireAtMs}`,
      title: next.title,
      body: next.body,
      onOpen: () => {
        go({ at: 'today' });
        if (next.taskId) openTask(next.taskId);
      },
    });
    from.current = Math.max(from.current, next.fireAtMs - 1);
    advance(next.fireAtMs);
  });
  return null;
}
