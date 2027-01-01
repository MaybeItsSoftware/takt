// Other services: Google's calendars, and lists out of Checkvist.

import { useEffect, useId, useState } from 'preact/hooks';
import { call, useStatus, useView } from '../client';
import { dayName, time } from '../format';
import { askGoogle, googleSetUp } from '../google';
import type { CalendarState } from '../worker/google';
import { edit, say } from './actions';
import { Dropdown, Switch } from './parts';
import { go } from './router';
import { Group, Setting } from './settings-parts';

interface Calendar {
  id: string;
  name: string;
  primary: boolean;
  canWrite: boolean;
  color: string | null;
}

interface Settings {
  calendarId: string | null;
  importEvents: boolean;
  agendaCalendarIds: string[];
  taskEvents: boolean;
}

export function ConnectionsPage() {
  return (
    <>
      <GoogleCalendar />
      <Checkvist />
    </>
  );
}

/** Opens Google's window. Answers whether it was agreed to. */
export async function connectGoogle(email: string | null): Promise<boolean> {
  try {
    await call('google.connect', await askGoogle(email));
    return true;
  } catch (error) {
    say({ text: (error as Error).message, problem: true });
    return false;
  }
}

function GoogleCalendar() {
  const { status } = useStatus();
  const { data: state } = useView<CalendarState>('google.state');
  const { data: settings } = useView<Settings>('view.calendarSettings');
  const [calendars, setCalendars] = useState<Calendar[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const connected = state?.connected ?? false;
  useEffect(() => {
    if (!connected) return setCalendars(null);
    let current = true;
    call<Calendar[]>('google.calendars').then(
      (all) => {
        if (!current) return;
        setCalendars(all);
        setProblem(null);
      },
      (error: Error) => current && setProblem(error.message),
    );
    return () => void (current = false);
  }, [connected]);
  if (!state || !settings) return null;
  if (!googleSetUp) {
    return (
      <Group title="Google Calendar">
        <p class="quiet">Google Calendar isn’t set up for this site yet. It works in Takt’s other apps.</p>
      </Group>
    );
  }
  const save = (change: Partial<Settings>) =>
    void edit('google.save', { ...settings, ...change });
  const shown = new Set(settings.agendaCalendarIds);
  const wrong = problem ?? state.problem;
  return (
    <Group title="Google Calendar">
      {connected ? null : (
        <>
          {state.wanted ? (
            <p class="quiet settings-note">
              Google lets a web page in for an hour at a time, so it has to be asked again.
            </p>
          ) : null}
          <button
            type="button"
            class="button primary"
            onClick={() => void connectGoogle(status.email)}
          >
            {state.wanted ? 'Connect Google again' : 'Connect Google Calendar'}
          </button>
        </>
      )}
      {wrong && connected ? <p class="problem settings-note">{wrong}</p> : null}
      {connected && calendars ? (
        <>
          <Setting label="Put timed tasks on">
            <Dropdown
              label="Put timed tasks on"
              value={settings.calendarId ?? ''}
              options={[
                { value: '', label: 'No calendar' },
                ...calendars
                  .filter((one) => one.canWrite)
                  .map((one) => ({ value: one.id, label: one.name, color: one.color })),
              ]}
              onChange={(value) => save({ calendarId: value || null })}
            />
          </Setting>
          {settings.calendarId ? (
            <>
              <Setting label="Timed tasks appear as">
                <Dropdown
                  label="Timed tasks appear as"
                  value={settings.taskEvents ? 'event' : 'task'}
                  options={[
                    { value: 'event', label: 'Calendar event' },
                    { value: 'task', label: 'Google Task' },
                  ]}
                  onChange={(value) => save({ taskEvents: value === 'event' })}
                />
              </Setting>
              {settings.taskEvents ? null : (
                <p class="quiet settings-note">Takt on a Mac puts them in Google Tasks.</p>
              )}
              <Switch
                label="Make tasks from events added in Google"
                on={settings.importEvents}
                onChange={(importEvents) => save({ importEvents })}
              />
            </>
          ) : null}
          <h3 class="settings-sub">Show in Today</h3>
          {calendars.map((one) => (
            <Switch
              key={one.id}
              label={one.name}
              on={shown.has(one.id)}
              onChange={(on) =>
                save({
                  agendaCalendarIds: on
                    ? [...settings.agendaCalendarIds, one.id]
                    : settings.agendaCalendarIds.filter((id) => id !== one.id),
                })
              }
            />
          ))}
          {state.lastAtMs ? (
            <p class="quiet settings-note">
              In step {dayName(new Date(state.lastAtMs)).toLowerCase()} at{' '}
              {time(new Date(state.lastAtMs))}
            </p>
          ) : null}
          <button
            type="button"
            class="button"
            onClick={() => void edit('google.disconnect')}
          >
            Disconnect this browser
          </button>
        </>
      ) : null}
    </Group>
  );
}

interface AgendaEvent {
  id: string;
  title: string;
  startMs: number | null;
  endMs: number | null;
  allDay: boolean;
  calendarId: string | null;
  link: string | null;
}

/** Today's events, for the head of the day. */
export function Agenda(props: { minute: number }) {
  const { status } = useStatus();
  const { data: state } = useView<CalendarState>('google.state');
  const { data: settings } = useView<Settings>('view.calendarSettings');
  const from = new Date();
  from.setHours(0, 0, 0, 0);
  const to = new Date(from);
  to.setDate(to.getDate() + 1);
  const { data: events } = useView<AgendaEvent[]>(
    'google.agenda',
    { fromMs: from.getTime(), toMs: to.getTime() },
    props.minute,
  );
  if (!googleSetUp || !state || !settings?.agendaCalendarIds.length) return null;
  if (!state.connected) {
    return (
      <div class="agenda-ask">
        <span>Today’s events need Google again</span>
        <button type="button" class="button small" onClick={() => void connectGoogle(status.email)}>
          Connect
        </button>
      </div>
    );
  }
  if (!events?.length) return null;
  const now = Date.now();
  return (
    <section class="agenda">
      <div class="section-head">
        <h2>Calendar</h2>
        <span class="count">{events.length}</span>
      </div>
      <ul>
        {events.map((event) => {
          const past = !event.allDay && event.endMs !== null && event.endMs <= now;
          const line = (
            <>
              <span class="mono agenda-time">
                {event.allDay || event.startMs === null
                  ? 'All day'
                  : `${time(new Date(event.startMs))}–${time(new Date(event.endMs ?? event.startMs))}`}
              </span>
              <span>{event.title || 'Busy'}</span>
            </>
          );
          return (
            <li key={`${event.calendarId}.${event.id}`} class={past ? 'past-event' : undefined}>
              {event.link?.startsWith('https://') ? (
                <a href={event.link} target="_blank" rel="noopener noreferrer">
                  {line}
                </a>
              ) : (
                <span>{line}</span>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

interface Checklist {
  id: string;
  name: string;
}

function Checkvist() {
  const email = useId();
  const key = useId();
  const [typed, setTyped] = useState({ username: '', key: '' });
  const [found, setFound] = useState<{ token: string; lists: Checklist[] } | null>(null);
  const [brought, setBrought] = useState<Record<string, string>>({});
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const look = async () => {
    setBusy(true);
    setProblem(null);
    const answer = await edit<{ token: string; lists: Checklist[] }>(
      'outside.checkvist',
      typed,
      setProblem,
    );
    setBusy(false);
    if (!answer) return;
    setFound(answer);
    setTyped({ ...typed, key: '' });
  };
  const bring = async (list: Checklist) => {
    setBusy(true);
    const made = await edit<{ listId: string; added: number; updated: number }>(
      'outside.importCheckvist',
      { token: found!.token, ...list },
      setProblem,
    );
    setBusy(false);
    if (!made) return;
    setBrought((now) => ({ ...now, [list.id]: made.listId }));
    say({
      text: made.updated
        ? `${list.name}: ${made.added} added, ${made.updated} brought up to date`
        : `Imported ${list.name}`,
    });
  };
  return (
    <Group title="Import from Checkvist">
      {found ? (
        <>
          <ul class="people">
            {found.lists.map((list) => (
              <li key={list.id}>
                <span>{list.name}</span>
                {brought[list.id] ? (
                  <button
                    type="button"
                    class="button small"
                    onClick={() =>
                      go({
                        at: 'scope',
                        view: 'outline',
                        scope: { kind: 'list', listId: brought[list.id] },
                      })
                    }
                  >
                    Open
                  </button>
                ) : (
                  <button
                    type="button"
                    class="button small"
                    disabled={busy}
                    aria-label={`Import ${list.name}`}
                    onClick={() => void bring(list)}
                  >
                    Import
                  </button>
                )}
              </li>
            ))}
          </ul>
          {found.lists.length === 0 ? <p class="quiet">There are no lists there.</p> : null}
          <p class="quiet settings-note">
            Importing one again puts back the words and dates its tasks have in Checkvist.
          </p>
          <button type="button" class="button" onClick={() => setFound(null)}>
            Done
          </button>
        </>
      ) : (
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void look();
          }}
        >
          <div class="line">
            <label for={email}>Email</label>
            <input
              id={email}
              type="email"
              class="field"
              autocomplete="off"
              value={typed.username}
              onInput={(event) => setTyped({ ...typed, username: event.currentTarget.value })}
            />
          </div>
          <div class="line">
            <label for={key}>API key</label>
            <input
              id={key}
              type="password"
              class="field"
              autocomplete="off"
              value={typed.key}
              onInput={(event) => setTyped({ ...typed, key: event.currentTarget.value })}
            />
          </div>
          <button
            type="submit"
            class="button"
            disabled={busy || !typed.username.trim() || !typed.key.trim()}
          >
            Find my lists
          </button>
        </form>
      )}
      {problem ? (
        <p class="problem settings-note" role="alert">
          {problem}
        </p>
      ) : null}
    </Group>
  );
}
