// A task's rarer fields, repeats, notes and conditions, on a desktop and a
// phone that sync with each other.
import { call, DESKTOP, PHONE, run, shot, step, task } from './harness.mjs';

const DAY = 86_400_000;

await run(async ({ signUp, signIn }) => {
  const desktop = await signUp(DESKTOP);
  const pane = (page) => page.getByLabel('Task details');
  const visible = (locator) => locator.first().waitFor();
  const add = (text, more = {}) => call(desktop, 'task.add', { text, today: true, ...more });
  /** Opens one of the fields the pane leaves out until asked. */
  const detail = async (page, name) => {
    await pane(page).getByRole('button', { name: 'Add a detail' }).click();
    await page.getByRole('menuitem', { name, exact: true }).click();
  };
  const choose = async (page, label, option) => {
    await pane(page).getByRole('button', { name: new RegExp(`^${label}:`) }).click();
    await page.getByRole('option', { name: option, exact: true }).click();
  };
  const settle = (page) => page.waitForTimeout(400);

  const paint = await add('Paint the shed door 2h');
  const sand = await add('Sand the door 45m');
  await add('Buy undercoat');
  await add('Measure the gap', { parentId: paint, today: false });
  await desktop.goto(new URL(`/today?task=${paint}`, desktop.url()).href);
  await visible(pane(desktop).getByLabel('Title'));
  await shot(desktop, 'desktop-calm');

  // Blocked by: one that exists, and one made for it.
  await detail(desktop, 'Blocked by');
  await pane(desktop).getByRole('button', { name: 'Add a task' }).click();
  await desktop.getByLabel('Find a task, or name a new one').fill('Sand');
  await shot(desktop, 'desktop-blocker');
  // In the picker: its answer may come after the list's own row is found.
  await desktop
    .getByRole('dialog', { name: 'Blocked by' })
    .getByRole('button', { name: /^Sand the door/ })
    .click();
  await visible(pane(desktop).getByRole('button', { name: 'Remove Sand the door' }));
  await pane(desktop).getByRole('button', { name: 'Add a task' }).click();
  await desktop.getByLabel('Find a task, or name a new one').fill('Borrow a brush');
  await desktop.getByRole('button', { name: 'Make “Borrow a brush” first' }).click();
  await visible(pane(desktop).getByRole('button', { name: 'Remove Borrow a brush' }));
  step('blocked by a task, and by one made for it');

  await detail(desktop, 'Waiting on');
  await pane(desktop).getByLabel('Waiting on').fill('Sam');
  await pane(desktop).getByLabel('Waiting on').press('Enter');
  await pane(desktop).getByRole('button', { name: /^Chase on:/ }).click();
  await desktop.getByRole('button', { name: 'Next month' }).click();
  await desktop.locator('.calendar-grid button').nth(9).click();
  await choose(desktop, 'Chase again', 'Every 3 days');
  step('waiting on someone, chased every three days');

  // What it needs: made while choosing, one of them turned to "not".
  await detail(desktop, 'What it needs');
  await pane(desktop).getByRole('button', { name: 'Add a condition' }).click();
  const conditions = desktop.getByLabel('Search conditions or add one');
  for (const name of ['Home', 'Workshop']) {
    await conditions.fill(name);
    await desktop.getByRole('button', { name: `Add “${name}”` }).click();
    await visible(desktop.getByRole('checkbox', { name, checked: true }));
  }
  await shot(desktop, 'desktop-needs');
  await desktop.getByRole('button', { name: 'Done', exact: true }).click();
  await visible(pane(desktop).getByRole('button', { name: 'Home or Workshop' }));
  await pane(desktop).getByRole('button', { name: 'Add a condition' }).click();
  await conditions.fill('Raining');
  await desktop.getByRole('button', { name: 'Add “Raining”' }).click();
  await desktop.getByRole('button', { name: 'Not Raining' }).click();
  await desktop.keyboard.press('Escape');
  await visible(pane(desktop).getByRole('button', { name: 'Not Raining' }));
  step('needs any of two conditions, and not a third');

  await detail(desktop, 'Link');
  const link = pane(desktop).getByLabel('Add a link');
  await link.fill('javascript:alert(1)');
  await link.press('Enter');
  await visible(desktop.getByText('Paste a whole address'));
  await link.fill('https://example.com/paint');
  await link.press('Enter');
  const made = pane(desktop).locator('a[href="https://example.com/paint"]');
  await visible(made);
  step('a link added, and a script refused');

  await detail(desktop, 'Shortest sitting');
  await pane(desktop).getByLabel('At least').fill('30m');
  await pane(desktop).getByLabel('At least').press('Enter');
  await detail(desktop, 'Times to do it');
  await pane(desktop).getByLabel('Times').fill('2');
  await pane(desktop).getByLabel('Times').press('Enter');
  await detail(desktop, 'Matrix place');
  await choose(desktop, 'Matrix', 'Schedule');
  await detail(desktop, 'Regular work on it');
  await pane(desktop).getByRole('button', { name: 'Work on it regularly' }).click();
  const commitment = desktop.getByRole('dialog', { name: 'Commitment' });
  await commitment.getByLabel('Name').fill('Half an hour of painting');
  for (const day of ['Tue', 'Thu', 'Sat', 'Sun']) {
    await commitment.getByRole('button', { name: day, exact: true }).click();
  }
  await commitment.getByRole('button', { name: 'On a day', exact: true }).click();
  await commitment.getByRole('button', { name: /^Ends on:/ }).click();
  await shot(desktop, 'desktop-commitment');
  await desktop.locator('.calendar-grid button').last().click();
  await commitment.getByRole('button', { name: 'Save' }).click();
  await visible(pane(desktop).getByText('Mon, Wed, Fri'));
  step('sitting, times, matrix place and a commitment');

  // Notes at full size, with Markdown that tries its luck.
  await pane(desktop).getByRole('button', { name: 'Notes at full size' }).click();
  await desktop.getByLabel('Notes, full size').fill(
    [
      '# Plan',
      'Two coats, **not** one.',
      '',
      '- [x] Sandpaper',
      '- [ ] [Undercoat](https://example.com/undercoat)',
      '',
      '<img src=x onerror="window.broken = 1">',
      '[Press](javascript:window.broken=1)',
      '',
      '| Coat | Dries |',
      '| --- | --- |',
      '| First | 4h |',
    ].join('\n'),
  );
  await desktop.getByRole('button', { name: 'Preview' }).click();
  const read = desktop.locator('.markdown');
  await visible(read.getByRole('heading', { name: 'Plan' }));
  await visible(read.locator('a[href="https://example.com/undercoat"]'));
  await shot(desktop, 'desktop-notes');
  const unsafe = await read.locator('img, script, a[href^="javascript"]').count();
  if (unsafe || (await desktop.evaluate(() => window.broken))) throw new Error('a note ran');
  await desktop.getByRole('button', { name: 'Close notes' }).click();
  step('notes read as Markdown, with nothing in them run');

  await pane(desktop).locator('.editor').evaluate((one) => one.scrollTo(0, 0));
  await shot(desktop, 'desktop-full-top');
  await pane(desktop).locator('.editor').evaluate((one) => one.scrollTo(0, 480));
  await shot(desktop, 'desktop-full-middle');
  await pane(desktop).locator('.editor').evaluate((one) => one.scrollTo(0, 99999));
  await shot(desktop, 'desktop-full-end');

  // Everything above, in the second browser.
  const phone = await signIn(PHONE);
  // What is blocked isn't in the day, as on the Mac; what blocks it is.
  await visible(task(phone, 'Sand the door'));
  await phone.goto(new URL(`/today?task=${paint}`, phone.url()).href);
  const there = pane(phone);
  await visible(there.getByRole('button', { name: 'Home or Workshop' }));
  await visible(there.getByRole('button', { name: 'Remove Borrow a brush' }));
  await visible(there.getByText('Mon, Wed, Fri'));
  await visible(there.getByRole('button', { name: 'Matrix: Schedule' }));
  if ((await there.getByLabel('Waiting on', { exact: true }).inputValue()) !== 'Sam') throw new Error('not waiting');
  await shot(phone, 'phone-full-top');
  await there.getByRole('button', { name: 'Home or Workshop' }).scrollIntoViewIfNeeded();
  await shot(phone, 'phone-full-middle');
  await there.getByRole('button', { name: 'Home or Workshop' }).click();
  await shot(phone, 'phone-needs');
  await phone.getByRole('checkbox', { name: 'Workshop' }).click();
  await phone.getByRole('button', { name: 'Done', exact: true }).click();
  await visible(there.getByRole('button', { name: 'Home', exact: true }));
  await visible(pane(desktop).getByRole('button', { name: 'Home', exact: true }));
  step('the phone has it all, and its change comes back');
  await there.getByRole('button', { name: 'Notes at full size' }).click();
  await phone.getByRole('button', { name: 'Preview' }).click();
  await visible(phone.locator('.markdown h3'));
  await shot(phone, 'phone-notes');
  await phone.getByRole('button', { name: 'Close notes' }).click();

  // A repeat: preset, then one turn of it or all of them.
  await phone.goto(new URL(`/today?task=${sand}`, phone.url()).href);
  await visible(there.getByText('Holds up'));
  await choose(phone, 'Repeats', 'Every week');
  await there.getByRole('button', { name: 'Day', exact: true }).click();
  await settle(phone);
  const nextWeek = new Date(Date.now() + 7 * DAY);
  await there.getByRole('button', { name: /^Due on:/ }).click();
  if (nextWeek.getMonth() !== new Date().getMonth()) {
    await phone.getByRole('button', { name: 'Next month' }).click();
  }
  await phone.locator('.calendar-grid button').nth(nextWeek.getDate() - 1).click();
  await visible(phone.getByText(/comes round again on/));
  await shot(phone, 'phone-clash');
  await phone.getByRole('button', { name: /^Keep both/ }).click();
  await phone.waitForFunction(
    async () => {
      const { call } = await import('/src/client.ts');
      const rows = await call('view.search', { query: 'Sand the door' });
      return rows.length === 2;
    },
    null,
    { timeout: 20000 },
  );
  step('moved onto its next turn, and both kept');
  await there.getByLabel('Title').fill('Sand the door again');
  await there.getByLabel('Title').press('Enter');
  await phone.getByRole('button', { name: 'Only this one' }).click();
  await visible(phone.locator('.content').getByText('Sand the door again'));
  // The list and the pane are each read again; the pane may be second.
  await settle(phone);
  await there.getByRole('button', { name: 'Delete task' }).click();
  await visible(phone.getByRole('dialog').getByText('Delete “Sand the door again”?'));
  await shot(phone, 'phone-skip');
  await phone.getByRole('button', { name: 'Skip this turn' }).click();
  await phone.waitForFunction(
    async () => {
      const { call } = await import('/src/client.ts');
      const rows = await call('view.search', { query: 'Sand the door' });
      return rows.some((row) => row.status === 'open' && row.repeats && row.title === 'Sand the door');
    },
    null,
    { timeout: 20000 },
  );
  step('one turn renamed and skipped; the next has its own name back');

  // A daily that is a habit.
  const write = await call(desktop, 'task.add', { text: 'Write', today: true });
  await desktop.goto(new URL(`/today?task=${write}`, desktop.url()).href);
  await pane(desktop).getByRole('switch', { name: 'Daily' }).click();
  await pane(desktop).getByRole('button', { name: 'Every few days' }).click();
  await pane(desktop).getByLabel('Every', { exact: true }).fill('3');
  await pane(desktop).getByLabel('Every', { exact: true }).press('Enter');
  await choose(desktop, 'Appears in', 'This week');
  await choose(desktop, 'If missed', 'Stays until done');
  await choose(desktop, 'Ends', 'On a day');
  await detail(desktop, 'Goal in pages or words');
  await pane(desktop).getByLabel('Counted in').fill('pages');
  await pane(desktop).getByLabel('Counted in').press('Enter');
  await pane(desktop).getByLabel('A day', { exact: true }).fill('4');
  await pane(desktop).getByLabel('A day', { exact: true }).press('Enter');
  await settle(desktop);
  await shot(desktop, 'desktop-habit');
  const saved = await call(desktop, 'view.task', { id: write });
  const { habit, dailyPlan } = saved;
  if (
    dailyPlan.intervalDays !== 3 ||
    habit.placement !== 'this-week' ||
    habit.dropsAtDayEnd ||
    habit.expiry !== 'date' ||
    habit.daily !== 4
  ) {
    throw new Error(JSON.stringify(saved));
  }
  await pane(desktop).getByRole('button', { name: 'Delete task' }).click();
  await desktop.getByRole('button', { name: /^Stop it repeating/ }).click();
  await visible(pane(desktop).getByRole('switch', { name: 'Daily', checked: false }));
  step('a habit every three days with a goal and an end, then stopped');

  // Conditions on a page of their own.
  await desktop.goto(new URL('/settings/conditions', desktop.url()).href);
  await desktop.getByLabel('New condition').fill('Desk');
  await desktop.getByRole('button', { name: 'Add', exact: true }).first().click();
  const openRow = (page, name) => page.getByRole('button', { name: new RegExp(`^${name}`), expanded: false });
  await openRow(desktop, 'Home').first().click();
  await desktop.getByRole('button', { name: /^What Home provides:/ }).click();
  await desktop.getByRole('checkbox', { name: 'Desk' }).click();
  await desktop.getByRole('button', { name: 'Done', exact: true }).click();
  await visible(desktop.getByRole('button', { name: 'What Home provides: Desk' }));
  await visible(desktop.getByRole('button', { name: /^Paint the shed door/ }));
  await desktop.getByRole('switch', { name: 'Start each day afresh' }).click();
  await settle(desktop);
  await desktop.getByLabel('New place').fill('Timber yard 53.8008, -1.5491');
  await desktop.getByLabel('New place').press('Enter');
  await visible(desktop.getByLabel('Show Timber yard on a map'));
  await shot(desktop, 'desktop-conditions');
  await desktop.getByRole('button', { name: 'Options for Workshop' }).click();
  await desktop.getByRole('menuitem', { name: 'Merge into another' }).click();
  await desktop.getByRole('option', { name: 'Home' }).click();
  await visible(desktop.getByText('Show 1 archived'));
  await phone.goto(new URL('/settings/conditions', phone.url()).href);
  await visible(phone.getByText('Show 1 archived'));
  await openRow(phone, 'Home').first().click();
  await visible(phone.getByRole('button', { name: 'What Home provides: Desk' }));
  await shot(phone, 'phone-conditions');
  step('conditions provide, merge and start the day, on both');
});
