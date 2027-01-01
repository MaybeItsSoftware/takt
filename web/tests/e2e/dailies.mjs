// Dailies in an order of their own, the day's and the week's totals, and how
// a daily is going.
import { call, DESKTOP, dragTo, menu, PHONE, run, shot, step, task, until, wait } from './harness.mjs';

const order = (page) => page.locator('[data-drag-zone="dailies"] .row-title').allInnerTexts();

await run(async ({ signUp, signIn }) => {
  const desk = await signUp(DESKTOP);
  // With nothing planned they are in the ranking, not a list of their own.
  await call(desk, 'task.add', { text: 'Planned', today: true });
  const ids = {};
  for (const title of ['Stretch', 'Read', 'Walk']) {
    ids[title] = await call(desk, 'task.add', { text: title });
    await call(desk, 'daily.save', { taskId: ids[title], weekdays: [1, 2, 3, 4, 5, 6, 7], targetSeconds: 1800 });
  }
  await until(() => order(desk), ['Stretch', 'Read', 'Walk'], 'the dailies');
  await dragTo(desk, task(desk, 'Walk'), task(desk, 'Stretch'), { at: 0.1 });
  await until(() => order(desk), ['Walk', 'Stretch', 'Read'], 'dragged');
  await menu(desk, 'Walk', 'Move down');
  await until(() => order(desk), ['Stretch', 'Walk', 'Read'], 'moved down');
  await menu(desk, 'Read', 'Move up');
  await until(() => order(desk), ['Stretch', 'Read', 'Walk'], 'moved up');
  const phone = await signIn(PHONE);
  await until(() => order(phone), ['Stretch', 'Read', 'Walk'], 'the phone’s');
  step('dailies are dragged and moved into order, there and on the phone');

  await call(desk, 'task.logTime', { id: ids.Read, seconds: 1200 });
  const post = await call(desk, 'task.add', { text: 'Post the letter', today: true });
  await desk.getByRole('checkbox', { name: 'Complete Post the letter' }).click();
  await desk.locator('.finish summary').click();
  await wait(desk.locator('.totals').getByText('1 done, 20m').first());
  await until(() => desk.locator('.totals dd').allInnerTexts(), ['1 done, 20m', '1 done, 20m'], 'totals');
  await shot(desk, 'desktop-today-totals');
  step('what was done today and this week is counted');

  await desk.getByRole('checkbox', { name: 'Complete Read' }).click();
  await desk.goto(new URL(`/today?task=${ids.Read}`, desk.url()).href);
  const going = desk.locator('.details section:has(.going)');
  await wait(going.getByText('1 of 7 days, 20m'));
  await going.scrollIntoViewIfNeeded();
  await shot(desk, 'desktop-daily-progress');
  await desk.goto(new URL(`/today?task=${post}`, desk.url()).href);
  await wait(desk.locator('.details .past'));
  if (await desk.locator('.going').count()) throw new Error('a plain task has a daily’s progress');
  step('a daily says how it is going');
});
