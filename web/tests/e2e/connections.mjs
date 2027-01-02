// Google Calendar and Checkvist, with this test answering for both: nothing
// here reaches either.
import { call, DESKTOP, PHONE, run, shot, step, task, until, wait } from './harness.mjs';

const json = (route, body, status = 200) =>
  route.fulfill({
    status,
    contentType: 'application/json',
    headers: { 'Access-Control-Allow-Origin': '*' },
    body: JSON.stringify(body),
  });
const allow = (route) =>
  route.fulfill({
    status: 204,
    headers: {
      'Access-Control-Allow-Origin': '*',
      'Access-Control-Allow-Headers': 'authorization,content-type',
      'Access-Control-Allow-Methods': 'GET,POST,PATCH,DELETE',
    },
  });

/** A Google with two calendars, whose leave can be taken back. */
async function google(context) {
  const events = new Map();
  const state = { events, refuses: false, writes: 0 };
  let stamp = Date.now();
  const touch = (event) => ({ ...event, updated: new Date((stamp += 1000)).toISOString() });
  state.change = (id, change) => events.set(id, touch({ ...events.get(id), ...change }));
  await context.route('https://accounts.google.com/**', (route) => {
    const asked = new URL(route.request().url());
    const back = new URLSearchParams({
      access_token: 'leave',
      expires_in: '3600',
      scope: asked.searchParams.get('scope'),
      state: asked.searchParams.get('state'),
    });
    return route.fulfill({
      contentType: 'text/html',
      body: `<script>location.replace(${JSON.stringify(
        `${asked.searchParams.get('redirect_uri')}#${back}`,
      )})</script>`,
    });
  });
  await context.route('https://www.googleapis.com/**', (route) => {
    const request = route.request();
    if (request.method() === 'OPTIONS') return allow(route);
    if (state.refuses || request.headers().authorization !== 'Bearer leave') {
      return json(route, { error: { message: 'Invalid Credentials' } }, 401);
    }
    const url = new URL(request.url());
    if (url.pathname.endsWith('/calendarList')) {
      return json(route, {
        items: [
          { id: 'mine', summary: 'Mine', accessRole: 'owner', primary: true },
          { id: 'team', summary: 'Team', accessRole: 'reader' },
        ],
      });
    }
    const at = (hour, minute = 0) => new Date(new Date().setHours(hour, minute, 0, 0)).toISOString();
    if (url.pathname.includes('/calendars/team/')) {
      return json(route, {
        items: [
          { id: 'standup', status: 'confirmed', summary: 'Standup', htmlLink: 'https://calendar.google.com/x',
            start: { dateTime: at(9) }, end: { dateTime: at(9, 15) } },
          { id: 'away', status: 'confirmed', summary: 'Sam away',
            start: { date: '2020-01-01' }, end: { date: '2040-01-01' } },
        ],
      });
    }
    const id = url.pathname.split('/events/')[1];
    if (request.method() === 'GET') {
      return json(route, { items: [...events.values()], nextSyncToken: 'next' });
    }
    state.writes += 1;
    if (request.method() === 'DELETE') {
      events.delete(id);
      return route.fulfill({ status: 204, headers: { 'Access-Control-Allow-Origin': '*' } });
    }
    const body = request.postDataJSON();
    const event = touch({ status: 'confirmed', ...events.get(id), ...body, id: id ?? body.id });
    events.set(event.id, event);
    return json(route, event);
  });
  return state;
}

await run(async ({ signUp }) => {
  const desk = await signUp(DESKTOP);
  const calendar = await google(desk.context());
  const soon = new Date(Date.now() + 2 * 86_400_000);
  soon.setHours(10, 0, 0, 0);
  const id = await call(desk, 'task.create', { text: 'Ring Sam', startAtMs: soon.getTime() });

  await desk.goto(new URL('/settings/connections', desk.url()).href);
  await desk.getByRole('button', { name: 'Connect Google Calendar' }).click();
  await desk.getByRole('button', { name: /^Put timed tasks on/ }).click();
  if (await desk.getByRole('option', { name: 'Team' }).count()) throw new Error('offered a calendar it can’t write');
  await desk.getByRole('option', { name: 'Mine' }).click();
  await until(() => [...calendar.events.values()].map((one) => one.summary), ['Ring Sam'], 'the event');
  const [event] = calendar.events.values();
  if (Date.parse(event.start.dateTime) !== soon.getTime()) throw new Error(JSON.stringify(event));
  step('a timed task is put on the calendar chosen');

  await desk.getByRole('switch', { name: 'Team' }).click();
  await shot(desk, 'desktop-connections');
  await desk.goto(new URL('/today', desk.url()).href);
  await wait(desk.locator('.agenda').getByText('Standup'));
  await wait(desk.locator('.agenda').getByText('Sam away'));
  await shot(desk, 'desktop-agenda');
  step('today has the day’s events');

  // Moved and renamed in Google; `google.save` asks for a pass at once.
  const pass = async () =>
    call(desk, 'google.save', await call(desk, 'view.calendarSettings'));
  const later = new Date(soon.getTime() + 3_600_000);
  calendar.change(event.id, {
    summary: 'Ring Sam back',
    start: { dateTime: later.toISOString() },
    end: { dateTime: new Date(later.getTime() + 1_800_000).toISOString() },
  });
  await pass();
  await until(async () => (await call(desk, 'view.task', { id })).title, 'Ring Sam back', 'the task');
  const moved = await call(desk, 'view.task', { id });
  if (moved.startAtMs !== later.getTime()) throw new Error('it didn’t move');
  await call(desk, 'task.edit', { id, patch: { title: 'Ring Sam tonight' } });
  await pass();
  await until(() => calendar.events.get(event.id)?.summary, 'Ring Sam tonight', 'the event renamed');
  const writes = calendar.writes;
  await pass();
  await desk.waitForTimeout(1500);
  if (calendar.writes !== writes) throw new Error('wrote with nothing changed');
  await call(desk, 'task.delete', { id });
  await pass();
  await until(() => calendar.events.size, 0, 'the event gone');
  step('each follows the other, and nothing is written twice');

  // Google's leave ends.
  calendar.refuses = true;
  await pass();
  await desk.reload();
  await wait(desk.getByText('Today’s events need Google again'));
  await shot(desk, 'desktop-agenda-again');
  calendar.refuses = false;
  await desk.locator('.agenda-ask').getByRole('button', { name: 'Connect' }).click();
  await wait(desk.locator('.agenda').getByText('Standup'));
  step('when Google’s leave ends it is asked for again');

  // Checkvist.
  await desk.context().route('https://checkvist.com/**', (route) => {
    const request = route.request();
    if (request.method() === 'OPTIONS') return allow(route);
    const url = new URL(request.url());
    if (url.pathname.startsWith('/auth/')) {
      const { remote_key: key } = request.postDataJSON();
      return key === 'right' ? json(route, { token: 'let me in' }) : json(route, {}, 401);
    }
    if (url.searchParams.get('token') !== 'let me in') return json(route, {}, 401);
    if (url.pathname === '/checklists.json') return json(route, [{ id: 7, name: 'Shed' }]);
    return json(route, [
      { id: 1, parent_id: 0, content: 'Paint', status: 0, position: 1 },
      { id: 2, parent_id: 1, content: 'Buy brushes', status: 0, position: 1 },
    ]);
  });
  await desk.goto(new URL('/settings/connections', desk.url()).href);
  await desk.getByLabel('Email').fill('sam@example.com');
  await desk.getByLabel('API key').fill('wrong');
  await desk.getByRole('button', { name: 'Find my lists' }).click();
  await wait(desk.getByText('Checkvist refused the email or API key.'));
  await desk.getByLabel('API key').fill('right');
  await desk.getByRole('button', { name: 'Find my lists' }).click();
  await desk.getByRole('button', { name: 'Import Shed' }).click();
  await desk.getByRole('button', { name: 'Open', exact: true }).click();
  await wait(desk.getByRole('heading', { name: 'Shed', level: 1 }));
  await wait(task(desk, 'Buy brushes'));
  step('a list comes in from Checkvist');

  await desk.setViewportSize(PHONE);
  await desk.goto(new URL('/settings/connections', desk.url()).href);
  await wait(desk.getByRole('button', { name: /^Put timed tasks on/ }));
  await shot(desk, 'phone-connections');
});
