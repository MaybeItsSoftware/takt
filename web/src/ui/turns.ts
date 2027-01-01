// What a repeating task is asked about: this turn of it, or all of them. The
// wording of a clash is the phones' (`RecurrenceClashes.kt`).

import { call } from '../client';
import { toDay } from '../format';
import type { Row } from '../types';
import { question } from './questions';

const DATES = ['dueDay', 'dueAtMs', 'startAtMs'];

const shortDay = (ms: number) =>
  new Date(ms)
    .toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })
    .replace(',', '');

/** What to send with an edit to a repeating task; nothing to leave it. */
export async function editing(
  task: Pick<Row, 'id' | 'title'>,
  patch: Record<string, unknown>,
): Promise<{ keepBoth?: boolean; thisTurn?: boolean } | null> {
  if (typeof patch.title === 'string' && patch.title !== task.title) {
    const choice = await question({
      title: 'Rename which turns?',
      choices: [
        { value: 'this', label: 'Only this one' },
        { value: 'all', label: 'This and every one after' },
      ],
    });
    return choice === null ? null : { thisTurn: choice === 'this' };
  }
  if (!DATES.some((field) => patch[field])) return {};
  // One that can’t be read is no reason to stop the move.
  const clash = await call<{ nextTurnMs: number; movedToMs: number } | null>('view.clash', {
    id: task.id,
    patch,
  }).catch(() => null);
  if (!clash) return {};
  const lands = toDay(new Date(clash.movedToMs)) === toDay(new Date(clash.nextTurnMs));
  const choice = await question({
    title: `${task.title} comes round again on ${shortDay(clash.nextTurnMs)}`,
    text: `Moving it to ${shortDay(clash.movedToMs)} ${lands ? 'lands on' : 'goes past'} that turn.`,
    choices: [
      { value: 'stack', label: 'Stack on that day', detail: 'One task stands for both days' },
      { value: 'both', label: 'Keep both', detail: 'Adds a one-off copy that does not repeat' },
    ],
  });
  return choice === null ? null : { keepBoth: choice === 'both' };
}

/** A daily's day and a repeat's turn can be let go without losing the rest. */
export async function deleting(
  task: Pick<Row, 'title'> & { daily?: boolean },
): Promise<'skip' | 'stop' | 'delete' | null> {
  const choice = await question({
    title: `Delete “${task.title}”?`,
    choices: task.daily
      ? [
          { value: 'skip', label: 'Skip today' },
          { value: 'stop', label: 'Stop it repeating', detail: 'Keeps the task and its history' },
          { value: 'delete', label: 'Delete the task', danger: true },
        ]
      : [
          { value: 'skip', label: 'Skip this turn' },
          { value: 'delete', label: 'Delete it and every turn after', danger: true },
        ],
  });
  return choice as 'skip' | 'stop' | 'delete' | null;
}
