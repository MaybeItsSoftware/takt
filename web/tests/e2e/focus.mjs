// Today arranged and put off, a focus block from its length to its break,
// where you are, and the review; on a computer and a phone on one account.
import { call, DESKTOP, PHONE, run, shot, step, task } from './harness.mjs';

const wait = (locator, options) => locator.waitFor({ timeout: 60000, ...options });
const menu = async (page, title, item) => {
  await page.getByRole('button', { name: `Options for ${title}`, exact: true }).first().click();
  await page.getByRole('menuitem', { name: item, exact: true }).click();
};
const planned = (page) => page.locator('[data-drag-zone="planned"] .row-title').allInnerTexts();
const order = async (page, wanted) => {
  for (let i = 0; i < 120; i++) {
    if ((await planned(page)).join() === wanted.join()) return;
    await page.waitForTimeout(500);
  }
  throw new Error(`the day reads ${await planned(page)}, not ${wanted}`);
};
const centre = async (locator) => {
  const box = await locator.boundingBox();
  return { x: box.x + box.width / 3, y: box.y + box.height / 2, top: box.y, height: box.height };
};

await run(async ({ signUp, signIn }) => {
  const options = {
    // Shown notifications, kept to be counted.
    permissions: ['notifications'],
  };
  const desk = await signUp(DESKTOP, options);
  await desk.evaluate(() => {
    localStorage.setItem('takt.focus.points', 'true');
    localStorage.setItem('takt.focus.break', '1');
  });
  await desk.addInitScript(() => {
    window.shown = [];
    window.Notification = class {
      static permission = 'granted';
      static requestPermission = async () => 'granted';
      constructor(title, { body }) {
        window.shown.push(`${title}: ${body}`);
      }
      close() {}
    };
  });
  await desk.reload();
  await wait(desk.locator('form.add input').first());
  const add = (text, today) => call(desk, 'task.add', { text, today });
  for (const text of ['Third 30m', 'Second 20m', 'First 45m']) await add(text, true);
  await add('Read the paper', false);
  await add('Call the bank 1h', false);

  const phone = await signIn(PHONE, { hasTouch: true, isMobile: true });
  await wait(task(phone, 'First'));
  const before = await planned(desk);

  // By mouse: the last planned task to the top.
  const from = await centre(task(desk, before[2]));
  const to = await centre(task(desk, before[0]));
  await desk.mouse.move(from.x, from.y);
  await desk.mouse.down();
  await desk.mouse.move(from.x + 4, from.y - 10, { steps: 3 });
  await desk.mouse.move(to.x, to.top + 4, { steps: 8 });
  await shot(desk, 'desktop-today-dragging');
  await desk.mouse.up();
  const dragged = [before[2], before[0], before[1]];
  await order(desk, dragged);
  if (await desk.locator('.details').count()) throw new Error('dropping a task opened it');
  await order(phone, dragged);
  step('dragging by mouse arranges the day, there and on the phone');

  // By touch: a finger held still first, then moved.
  const finger = await phone.context().newCDPSession(phone);
  const touch = (type, at) =>
    finger.send('Input.dispatchTouchEvent', {
      type,
      touchPoints: type === 'touchEnd' ? [] : [{ x: at.x, y: at.y }],
    });
  const start = await centre(task(phone, dragged[0]));
  const end = await centre(task(phone, dragged[2]));
  await touch('touchStart', start);
  await phone.waitForTimeout(500);
  for (let at = 1; at <= 6; at++) {
    await touch('touchMove', { x: start.x, y: start.y + ((end.y + end.height / 3 - start.y) * at) / 6 });
  }
  await shot(phone, 'phone-today-dragging');
  await touch('touchEnd');
  const touched = [before[0], before[1], before[2]];
  await order(phone, touched);
  await order(desk, touched);
  step('a finger held on a task drags it too');

  await menu(desk, before[1], 'Move up');
  await order(desk, [before[1], before[0], before[2]]);
  step('a planned task moves up from its menu');

  await menu(desk, before[2], 'Put off');
  await shot(desk, 'desktop-put-off');
  await desk.getByRole('option', { name: 'Tomorrow morning' }).click();
  await wait(desk.getByText('comes back tomorrow at 09:00'));
  await order(desk, [before[1], before[0]]);
  await desk.locator('.notice').getByRole('button', { name: 'Undo' }).click();
  await order(desk, [before[1], before[0], before[2]]);
  step('a task is put off until tomorrow, and undone');

  await menu(desk, 'First', 'Log time worked');
  await desk.getByRole('button', { name: '15m', exact: true }).click();
  await shot(desk, 'desktop-log-time');
  await desk.getByRole('button', { name: 'Log 15m' }).click();
  await wait(task(desk, 'First').getByText('15m/45m'));
  step('time worked is logged without the timer');

  // The Focus screen.
  const sidebar = desk.locator('.sidebar');
  await sidebar.getByRole('button', { name: 'Focus' }).click();
  await wait(desk.getByRole('heading', { name: 'Up next' }));
  await shot(desk, 'desktop-focus');
  await desk.getByRole('button', { name: 'Any length' }).click();
  await desk.getByRole('button', { name: '30m', exact: true }).click();
  await wait(desk.getByRole('button', { name: /free, until/ }));
  await desk.getByRole('button', { name: 'Finish something' }).click();
  await desk.getByRole('button', { name: /^Show \d/ }).click();
  await wait(desk.getByText('Needs at least 1h'));
  await shot(desk, 'desktop-focus-finish');
  await phone.goto(phone.url().replace(/today.*|$/, 'focus'));
  await wait(phone.getByRole('button', { name: /free, until/ }));
  await shot(phone, 'phone-focus');
  await desk.getByRole('button', { name: 'Make progress' }).click();
  await desk.getByRole('button', { name: /free, until/ }).click();
  await desk.getByRole('button', { name: 'Any length' }).click();
  step('the time you have rules out what doesn’t fit, on both');

  // A block as short as they go, left to run out.
  await desk.getByRole('button', { name: 'Start focus on Second' }).click();
  await desk.getByLabel('Another length').fill('1m');
  await shot(desk, 'desktop-focus-start');
  await desk.getByRole('button', { name: 'Start 1m' }).click();
  await wait(desk.locator('.running.large'));
  await desk.getByRole('button', { name: 'Start focus on First' }).click();
  await desk.getByRole('button', { name: 'Start 30m' }).click();
  await wait(desk.getByText('Next in this session'));
  await shot(desk, 'desktop-focus-running');
  await wait(phone.locator('.running.large'));
  await shot(phone, 'phone-focus-running');
  if (!/^\d+:\d\d - Focus/.test(await desk.title())) throw new Error(`titled ${await desk.title()}`);
  const ended = desk.getByRole('dialog', { name: 'Time’s up on “Second”' });
  await wait(ended, { timeout: 90000 });
  const told = await desk.evaluate(() => window.shown);
  if (told.join() !== 'Focus block finished: Second') throw new Error(`told ${told}`);
  step('the end of a block is told, and asked about');

  await ended.getByRole('button', { name: 'More' }).click();
  await ended.getByRole('button', { name: 'More' }).click();
  await wait(ended.getByText('×1.2'));
  await ended.getByLabel('Note').fill('Nearly there');
  await shot(desk, 'desktop-focus-rate');
  await ended.getByRole('button', { name: '1m break' }).click();
  await wait(desk.getByText('left of the break'));
  await wait(desk.getByText('1.2 points today'));
  await wait(phone.getByText('left of the break'));
  // The question is answered: the phone, which had it too, has nothing to ask.
  await wait(phone.getByRole('dialog', { name: 'Time’s up on “Second”' }), { state: 'detached' });
  await shot(phone, 'phone-focus-break');
  await wait(desk.getByText('The break is over'), { timeout: 90000 });
  const rested = await desk.evaluate(() => window.shown);
  if (rested[1] !== 'Break over: Second') throw new Error(`told ${rested}`);
  step('a rated block is followed by a break, and its end is told');

  await desk.getByRole('button', { name: 'Back to work' }).click();
  await wait(desk.locator('.running').getByText('so far').or(desk.locator('.running').getByText(/^.* of /)).first());
  await desk.getByRole('button', { name: 'Log, start the next' }).click();
  const went = desk.getByRole('dialog', { name: 'Second' });
  await went.getByRole('button', { name: 'Doesn’t count' }).click();
  await wait(desk.locator('.running').getByText('First'));
  await wait(phone.locator('.running').getByText('First'));
  step('logging a block starts the next in the queue');

  await desk.getByRole('button', { name: 'Done', exact: true }).click();
  const done = desk.getByRole('dialog', { name: 'First' });
  await done.getByRole('button', { name: 'Keep working' }).click();
  await wait(desk.getByRole('button', { name: 'Pause' }));
  await desk.getByRole('button', { name: 'Done', exact: true }).click();
  await done.getByRole('button', { name: 'Complete task' }).click();
  await wait(desk.getByText('Completed “First”'));
  await wait(desk.locator('.running'), { state: 'detached' });
  step('keeping on working asks nothing more, and done completes it');

  // The review of it all.
  await sidebar.getByRole('button', { name: 'Review' }).click();
  await wait(desk.locator('.by-task').getByText('First'));
  await shot(desk, 'desktop-review-day');
  await desk.getByRole('button', { name: 'Progress', exact: true }).click();
  await wait(desk.getByText('Finished and added'));
  await shot(desk, 'desktop-review-progress');
  await desk.getByRole('button', { name: 'Finished', exact: true }).click();
  await wait(task(desk, 'First'));
  await desk.getByRole('checkbox', { name: 'Reopen First' }).click();
  await wait(task(desk, 'First'), { state: 'detached' });
  await phone.goto(phone.url().replace('focus', 'review'));
  await wait(phone.locator('.by-task').getByText('Second'));
  await shot(phone, 'phone-review-day');
  await phone.getByRole('button', { name: 'Progress', exact: true }).click();
  await wait(phone.getByText('Finished and added'));
  await shot(phone, 'phone-review-progress');
  step('the review has the day, the period and what was finished');
});
