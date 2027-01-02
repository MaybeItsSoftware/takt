// What Takt says, and when, while it is open in some tab.

import { Dropdown, Switch } from './parts';
import { askPermission, usePermission } from './notify';
import { usePreference } from './preferences';
import { NO_REMINDERS, type ReminderChoice } from './reminders';
import { Group, Setting } from './settings-parts';

const clock = (minute: number) =>
  `${String(Math.floor(minute / 60)).padStart(2, '0')}:${String(minute % 60).padStart(2, '0')}`;

/** Every half hour, and whichever is chosen. */
const times = (chosen: number) =>
  [...new Set([...Array.from({ length: 48 }, (_, half) => half * 30), chosen])]
    .sort((a, b) => a - b)
    .map((minute) => ({ value: String(minute), label: clock(minute) }));

export function NotificationsPage() {
  const allowed = usePermission();
  const [choice, setChoice] = usePreference<ReminderChoice>('reminders', NO_REMINDERS);
  const change = (to: Partial<ReminderChoice>) => {
    setChoice({ ...choice, ...to });
    // Asked as the first one is turned on, which is a press of a button.
    if (Object.values(to).includes(true)) void askPermission();
  };
  const at = (label: string, field: 'dueTodayMinute' | 'dailiesLeftMinute') => (
    <Setting label={label}>
      <Dropdown
        label={label}
        value={String(choice[field])}
        options={times(choice[field])}
        onChange={(value) => change({ [field]: Number(value) })}
      />
    </Setting>
  );
  if (allowed === 'unsupported') {
    return (
      <p class="quiet">
        This browser can’t show notifications. On an iPhone, add Takt to the home screen first.
      </p>
    );
  }
  return (
    <>
      {allowed === 'denied' ? (
        <p class="problem settings-note">
          Notifications from Takt are blocked. Allow them in this browser’s settings for the site.
        </p>
      ) : null}
      {allowed === 'default' ? (
        <Group>
          <button type="button" class="button primary" onClick={() => void askPermission()}>
            Allow notifications
          </button>
        </Group>
      ) : null}
      <Group title="Remind me, while Takt is open">
        <Switch
          label="When a task is due"
          on={choice.dueTime}
          onChange={(dueTime) => change({ dueTime })}
        />
        <Switch
          label="What is due today"
          on={choice.dueToday}
          onChange={(dueToday) => change({ dueToday })}
        />
        {choice.dueToday ? at('Each morning at', 'dueTodayMinute') : null}
        <Switch
          label="Dailies still to do"
          on={choice.dailiesLeft}
          onChange={(dailiesLeft) => change({ dailiesLeft })}
        />
        {choice.dailiesLeft ? at('Each evening at', 'dailiesLeftMinute') : null}
      </Group>
    </>
  );
}
