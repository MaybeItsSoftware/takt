// Today in two browsers, one account, against the local stack (dev/up.sh and
// `npm run dev`): the app's sections, the finish time, and one focus timer
// driven from both. SHOTS=<folder> also saves screenshots.
import { chromium } from 'playwright';

const APP = `http://localhost:${process.env.TAKT_WEB_PORT ?? 5173}`;
const MAIL = 'http://localhost:58025';
const shots = process.env.SHOTS;
const email = `e2e-${Date.now()}@example.com`;
const password = 'only-for-this-machine-1';
const errors = [];

const browser = await chromium.launch();
async function client(name, viewport) {
  const page = await (await browser.newContext({ viewport })).newPage();
  page.setDefaultTimeout(30000);
  page.on('pageerror', (error) => errors.push(`${name}: ${error.message}`));
  await page.goto(APP);
  return page;
}
const step = (text) => console.log(`ok  ${text}`);
const shot = async (page, name) => {
  if (shots) await page.screenshot({ path: `${shots}/${name}.png` });
};
const task = (page, title) => page.locator('[data-task]', { hasText: title }).first();
const running = (page) => page.locator('.running');
const heading = (page, name) => page.getByRole('heading', { name, exact: true });
const wait = (locator, options) => locator.waitFor({ timeout: 60000, ...options });

try {
  const first = await client('first', { width: 1280, height: 800 });
  await first.getByRole('heading', { name: 'Sign in' }).waitFor();
  await shot(first, 'desktop-sign-in');
  await first.getByRole('button', { name: 'Create an account' }).click();
  await first.getByLabel('Email address').fill(email);
  await first.getByLabel('Password').fill(password);
  await first.getByRole('button', { name: 'Create an account' }).click();
  await first.getByText('for a link to confirm').waitFor();

  let link;
  for (let i = 0; i < 40 && !link; i++) {
    const found = await (await fetch(`${MAIL}/api/v1/search?query=to:${email}`)).json();
    if (found.messages?.length) {
      const mail = await (await fetch(`${MAIL}/api/v1/message/${found.messages[0].ID}`)).json();
      link = mail.Text.match(/https?:\/\/localhost:59999\/[^\s)\]]+/)?.[0];
    }
    if (!link) await new Promise((done) => setTimeout(done, 500));
  }
  if (!link) throw new Error('no confirmation email arrived');
  console.log('link', link.slice(0, 90));
  await first.goto(link);
  await first.locator('form.add input').first().waitFor();
  step('signed up');

  // The day in design/store/raw/android/01-today.png, made of nothing real.
  // The dev server serves the page's own module, so this is its worker.
  await first.evaluate(async () => {
    const { call } = await import('/src/client.ts');
    const list = async (name, color) => {
      const id = await call('list.add', { name });
      await call('list.edit', { id, name, color });
      return id;
    };
    const work = await list('Work', '#0a84ff');
    const home = await list('Home', '#3ecf8e');
    const add = (text, listId, today = false) => call('task.add', { text, listId, today });
    const day = (away) => {
      const date = new Date(Date.now() + away * 86400000);
      return new Intl.DateTimeFormat('en-CA').format(date);
    };
    await add('Fix the widget refresh 45m', work, true);
    await add('Groceries 40m', home, true);
    await add('Write the README 30m', work, true);
    const shots = await add('Take screenshots 20m', work, true);
    await call('task.edit', { id: shots, patch: { dueDay: day(1) } });
    // A new date refiles a task (the core's rule), so plan it again.
    await call('task.plan', { id: shots, on: true });
    const review = await add('Review sync protocol 1h', work);
    await call('task.edit', { id: review, patch: { dueDay: day(-1) } });
    const plants = await add('Water the plants', home);
    await call('task.edit', { id: plants, patch: { startAtMs: Date.now() - 1000 } });
    for (const [title, targetSeconds] of [
      ['Polish the outline rows', 1800],
      ['Read ‘A Pattern Language’', 1200],
    ]) {
      const id = await add(title, work);
      await call('daily.save', { taskId: id, weekdays: [1, 2, 3, 4, 5, 6, 7], targetSeconds });
    }
  });
  for (const name of ['Planned', 'Overdue', 'Starts today', 'Dailies']) {
    await wait(heading(first, name));
  }
  await first.getByText(/^done by \d\d:\d\d$/).waitFor();
  await first.getByText('0m of 3h 15m').waitFor();
  step('sections, finish time and estimate');

  const second = await client('second', { width: 390, height: 844 });
  await second.getByLabel('Email address').fill(email);
  await second.getByLabel('Password').fill(password);
  await second.getByRole('button', { name: 'Sign in', exact: true }).click();
  await wait(task(second, 'Polish the outline rows'));
  await first.waitForTimeout(4500);
  await shot(first, 'desktop-today');
  await shot(second, 'phone-today');
  await second.locator('.finish summary').click();
  await shot(second, 'phone-forecast');
  await second.locator('.finish summary').click();

  await first.getByRole('button', { name: 'Start focus on Fix the widget refresh' }).click();
  await wait(running(first).getByText('of 45m'));
  await wait(running(second).getByText('Fix the widget refresh'));
  step('a timer started in one browser runs in the other');

  await running(second).getByRole('button', { name: 'Pause' }).click();
  await wait(running(first).getByText('paused'));
  await running(first).getByRole('button', { name: 'Resume' }).click();
  await wait(running(second).getByRole('button', { name: 'Pause' }));
  step('paused on the phone, resumed on the desktop');

  await first.getByRole('button', { name: 'Start focus on Groceries' }).click();
  await wait(running(second).getByText('1 queued'));
  await first.waitForTimeout(4500);
  await shot(first, 'desktop-timer');
  await shot(second, 'phone-timer');
  await running(second).getByRole('button', { name: 'Done' }).click();
  await wait(running(first).getByRole('button', { name: 'Groceries' }));
  await wait(task(first, 'Fix the widget refresh'), { state: 'detached' });
  step('done on the phone: completed, and the queued task took over');

  await running(first).getByRole('button', { name: 'End session' }).click();
  await wait(running(second), { state: 'detached' });
  await wait(task(second, 'Groceries'));
  step('session ended; the task is still open');

  await second.context().setOffline(true);
  await second.getByRole('button', { name: 'Start focus on Write the README' }).click();
  await wait(second.getByText('Timers need a connection'));
  if (await running(second).count()) throw new Error('a timer started offline');
  await second.context().setOffline(false);
  step('no timer can be started offline');

  let banked = false;
  await first.getByRole('button', { name: 'Start focus on Write the README' }).click();
  await wait(running(second).getByText('Write the README'));
  await first.waitForTimeout(3000);
  first.context().on('request', (request) => {
    if (request.url().endsWith('/v1/push') && request.postData()?.includes('checkpointAt')) {
      banked = true;
    }
  });
  for (let i = 0; i < 90 && !banked; i++) await first.waitForTimeout(1000);
  if (!banked) throw new Error('the running block’s time was never banked');
  await first.reload();
  await wait(running(first).getByText('Write the README'));
  await running(first).getByRole('button', { name: 'End session' }).click();
  await wait(running(second), { state: 'detached' });
  step('the running time is banked, and the timer survives a reload');

  if (errors.length) throw new Error(errors.join('\n'));
  console.log('PASS');
} catch (error) {
  console.error('FAIL', error.message, errors);
  for (const context of browser.contexts()) {
    for (const page of context.pages()) {
      console.error(page.url(), (await page.locator('body').innerText()).slice(0, 900));
    }
  }
  process.exitCode = 1;
} finally {
  await browser.close();
}
