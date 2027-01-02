// Finding, keys, history, the full add form, themes, reminders and export.
import { readFile } from 'node:fs/promises';
import { call, DESKTOP, menu, PHONE, run, shot, step, task, until, wait } from './harness.mjs';

await run(async ({ signUp, signIn }) => {
  const desk = await signUp(DESKTOP, { permissions: ['notifications'] });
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
  const line = desk.locator('.content form.add input').first();
  await wait(line);

  // The full add form, begun on the add line.
  await line.fill('Pack the tent 45m');
  await desk.getByRole('button', { name: 'Add with more details' }).click();
  const form = desk.getByRole('dialog', { name: 'Add a task' });
  await wait(form.getByText('45m', { exact: false }).first());
  await form.getByLabel('Takes').fill('1h');
  await form.getByRole('button', { name: /^Priority/ }).click();
  await desk.getByRole('option').nth(1).click();
  await form.getByLabel('Notes').fill('With the spare pegs');
  await shot(desk, 'desktop-add-form');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await wait(task(desk, 'Pack the tent').getByText('1h'));
  step('the full add form, where what is chosen wins over what is typed');

  // The palette: a typed command, a list, a task, a command.
  await desk.keyboard.press('Escape');
  const open = async (text) => {
    await desk.keyboard.press('Control+k');
    await desk.getByRole('combobox', { name: 'Find' }).fill(text);
  };
  await task(desk, 'Pack the tent').locator('.row-open').click();
  await wait(desk.locator('.details'));
  await open('due friday 9am');
  await wait(desk.getByRole('option', { name: 'Due friday 9am' }));
  await shot(desk, 'desktop-palette-typed');
  await desk.keyboard.press('Enter');
  await wait(task(desk, 'Pack the tent').getByText('09:00'));
  await call(desk, 'list.add', { name: 'Camping', folderId: null });
  await open('camp');
  await wait(desk.getByRole('option', { name: /Camping/ }));
  await desk.keyboard.press('Enter');
  await wait(desk.getByRole('heading', { name: 'Camping', level: 1 }));
  await open('tent');
  await wait(desk.getByRole('option', { name: /Pack the tent/ }));
  await shot(desk, 'desktop-palette');
  await desk.keyboard.press('Escape');
  step('one box finds commands, lists and tasks, and runs typed ones');

  // The Mac's keys.
  await desk.getByLabel('Add a task').first().press('Escape');
  await desk.keyboard.press('Control+Shift+k').catch(() => {});
  await desk.keyboard.press('Escape');
  await desk.goto(new URL('/settings/keys', desk.url()).href);
  await wait(desk.locator('.key-line').first());
  await shot(desk, 'desktop-keys');
  await desk.getByLabel('Find a key or a command').fill('everything');
  const everything = desk.locator('[data-command="goEverything"]');
  await everything.getByRole('button', { name: 'Change the key for' }).click();
  await wait(desk.locator('.learning:focus'));
  await desk.keyboard.press('Control+Shift+y');
  await wait(everything.locator('kbd', { hasText: 'Y' }));
  await desk.goto(new URL('/today', desk.url()).href);
  await wait(line);
  await desk.keyboard.press('Control+Shift+y');
  await wait(desk.getByRole('heading', { name: 'Everything', level: 1 }));
  await desk.goto(new URL('/settings/keys', desk.url()).href);
  await desk.getByRole('button', { name: 'Use Takt’s keys' }).click();
  await wait(everything.locator('kbd', { hasText: 'Y' }), { state: 'detached' });
  step('a command is given another key, and the usual ones put back');

  // History.
  await call(desk, 'task.add', { text: 'Zebrafish', today: true });
  await call(desk, 'task.add', { text: 'Two', today: true });
  await call(desk, 'task.add', { text: 'Three', today: true });
  await desk.goto(new URL('/today', desk.url()).href);
  await wait(task(desk, 'Three'));
  await desk.locator('.account').getByRole('button', { name: /@example/ }).click();
  await desk.getByRole('menuitem', { name: 'History' }).click();
  const steps = desk.getByRole('dialog', { name: 'History' }).locator('.choice');
  await wait(steps.nth(2));
  await shot(desk, 'desktop-history');
  await steps.nth(2).click();
  await wait(task(desk, 'Three'), { state: 'detached' });
  await wait(task(desk, 'Two'), { state: 'detached' });
  await wait(task(desk, 'Zebrafish'));
  step('history goes back to an earlier step');

  // Search, with finished tasks when asked, and where one is filed.
  await desk.getByRole('checkbox', { name: 'Complete Zebrafish' }).click();
  await wait(desk.locator('.celebration'), { state: 'attached' });
  await desk.goto(new URL('/search', desk.url()).href);
  await desk.getByLabel('Search tasks and notes').fill('Zebrafish');
  await wait(desk.getByText('Nothing matches.'));
  await desk.getByRole('switch', { name: 'Include finished tasks' }).click();
  await wait(task(desk, 'Zebrafish'));
  await desk.getByLabel('Search tasks and notes').fill('pegs');
  await wait(task(desk, 'Pack the tent').getByText('spare pegs'));
  await shot(desk, 'desktop-search');
  await menu(desk, 'Pack the tent', 'Show in its list');
  await wait(desk.getByRole('heading', { name: 'Inbox', level: 1 }));
  await wait(desk.locator('.content .row.selected', { hasText: 'Pack the tent' }));
  step('search has finished tasks when asked, and shows where one is filed');

  // Asking first.
  await desk.goto(new URL('/settings/general', desk.url()).href);
  await desk.getByRole('switch', { name: 'Ask before deleting a task' }).click();
  await shot(desk, 'desktop-general');
  const saved = desk.waitForEvent('download');
  await desk.getByRole('button', { name: 'Markdown' }).click();
  const markdown = await readFile(await (await saved).path(), 'utf8');
  if (!markdown.includes('Pack the tent')) throw new Error(`exported ${markdown}`);
  await desk.goto(new URL('/today', desk.url()).href);
  await wait(task(desk, 'Pack the tent'));
  await menu(desk, 'Pack the tent', 'Delete');
  await desk.locator('dialog[open]').getByRole('button', { name: 'Cancel' }).click();
  await menu(desk, 'Pack the tent', 'Delete');
  await desk.locator('dialog[open]').getByRole('button', { name: 'Delete' }).click();
  await wait(task(desk, 'Pack the tent'), { state: 'detached' });
  step('everything is exported, and deleting asks first when told to');

  // Themes, here and on the account's other devices.
  const phone = await signIn(PHONE, { hasTouch: true, isMobile: true });
  const paper = (page) =>
    page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--paper').trim());
  const before = await paper(phone);
  await desk.goto(new URL('/settings/appearance', desk.url()).href);
  await wait(desk.locator('.theme-tile').first());
  await shot(desk, 'desktop-appearance');
  await desk.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Dark' }).click();
  await until(async () => (await paper(desk)) !== before, true, 'the page is dark');
  const dark = await paper(desk);
  await until(() => paper(phone), dark, 'the phone follows');
  await desk.locator('.theme-pick').nth(2).click();
  await until(async () => (await paper(desk)) !== dark, true, 'another theme');
  await shot(desk, 'desktop-appearance-other');
  await desk.getByRole('switch', { name: 'Only in this browser' }).click();
  await desk.locator('.theme-pick').first().click();
  await desk.getByRole('group', { name: 'Appearance' }).getByRole('button', { name: 'Light' }).click();
  await until(() => paper(desk), before, 'this browser’s own');
  await phone.waitForTimeout(1500);
  if ((await paper(phone)) === before) throw new Error('the phone followed a browser’s own theme');
  await desk.getByRole('button', { name: /^Font/ }).click();
  await desk.getByRole('option', { name: 'Inter' }).click();
  await until(
    () => desk.evaluate(() => getComputedStyle(document.body).fontFamily.includes('Inter')),
    true,
    'the face',
  );
  await desk.reload();
  await until(() => paper(desk), before, 'kept over a reload');
  step('a theme follows the account, and a browser can have its own');

  // Reminders, for what comes due while Takt is open.
  await desk.goto(new URL('/settings/notifications', desk.url()).href);
  await desk.getByRole('switch', { name: 'When a task is due' }).click();
  await shot(desk, 'desktop-notifications');
  const soon = await call(desk, 'task.add', { text: 'Ring the site', today: true });
  await call(desk, 'task.edit', { id: soon, patch: { dueAtMs: Date.now() + 3000 } });
  await until(
    () => desk.evaluate(() => window.shown.some((one) => one.includes('Ring the site'))),
    true,
    'the reminder',
  );
  await desk.waitForTimeout(1500);
  const told = await desk.evaluate(() => window.shown.length);
  if (told !== 1) throw new Error(`told ${told} times`);
  step('a task coming due is told, once');

  await desk.goto(new URL('/settings/about', desk.url()).href);
  await desk.getByRole('button', { name: 'Show', exact: true }).click();
  await shot(desk, 'desktop-about');
  await desk.getByRole('button', { name: 'Read the licence for Takt' }).click();
  await wait(desk.getByText('GNU AFFERO GENERAL PUBLIC LICENSE').first());
  step('the version, diagnostics and licences');

  // The phone's.
  await phone.getByRole('button', { name: 'Add with more details' }).click();
  await wait(phone.getByRole('dialog', { name: 'Add a task' }));
  await shot(phone, 'phone-add-form');
  await phone.getByRole('dialog').getByRole('button', { name: 'Cancel' }).click();
  for (const page of ['appearance', 'keys', 'notifications', 'general']) {
    await phone.goto(new URL(`/settings/${page}`, phone.url()).href);
    await wait(phone.locator('.settings-page h2'));
    await phone.waitForTimeout(300);
    await shot(phone, `phone-settings-${page}`);
    const wide = await phone.evaluate(() => document.documentElement.scrollWidth > innerWidth);
    if (wide) throw new Error(`${page} is wider than the phone`);
  }
  step('each of them on a phone');
});
