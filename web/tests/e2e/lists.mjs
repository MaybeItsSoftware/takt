// Lists and folders, the outline, the board, the matrix, filters, and a list
// shared between two accounts.
import { call, DESKTOP, dragTo, menu, PHONE, run, shot, step, task, until, wait } from './harness.mjs';

const pane = (page) => page.locator('dialog.ask[open]');
const named = async (page, name, action) => {
  await pane(page).locator('input').first().fill(name);
  await pane(page).getByRole('button', { name: action, exact: true }).click();
};
const side = (page, name) => page.locator('.side-line', { hasText: name }).first();
const sideNames = (page) => page.locator('.side-lists .side-name').allInnerTexts();
/** The outline as drawn: each title, indented by its depth. */
const outline = (page) =>
  page.locator('.outline-row').evaluateAll((rows) =>
    rows.map((row) => {
      const depth = Number(row.dataset.depth);
      return `${'-'.repeat(depth)}${row.querySelector('.row-title')?.textContent}`;
    }),
  );
const cards = (page, column) =>
  page.getByRole('region', { name: column, exact: true }).locator('.card-head .row-title').allInnerTexts();

await run(async ({ signUp, signIn, someone }) => {
  const desk = await signUp(DESKTOP);

  // Lists and folders.
  const add = async (kind, name) => {
    await desk.getByRole('button', { name: 'New list or folder' }).click();
    await desk.getByRole('menuitem', { name: kind, exact: true }).click();
    await named(desk, name, 'Add');
    await wait(side(desk, name));
  };
  await add('New folder', 'Work');
  await menu(desk, 'Work', 'New list in it');
  await named(desk, 'Launch', 'Add');
  await wait(desk.getByRole('heading', { name: 'Launch', level: 1 }));
  await add('New list', 'House');
  await add('New list', 'Garden');
  await until(() => sideNames(desk), ['Work', 'Launch', 'House', 'Garden'], 'the lists');
  await menu(desk, 'Garden', 'Move up');
  await until(() => sideNames(desk), ['Work', 'Launch', 'Garden', 'House'], 'after moving up');
  await dragTo(desk, side(desk, 'House'), side(desk, 'Work'));
  await until(() => sideNames(desk), ['Work', 'Launch', 'House', 'Garden'], 'after dragging in');
  await menu(desk, 'Work', 'Rename');
  await named(desk, 'Office', 'Rename');
  await menu(desk, 'House', 'Prioritise');
  await wait(desk.getByRole('heading', { name: 'Priorities' }));
  step('folders and lists are made, renamed, ordered and dragged');

  await menu(desk, 'Launch', 'List settings');
  await pane(desk).getByRole('button', { name: 'Emerald' }).click();
  await pane(desk).getByRole('button', { name: 'Work', exact: true }).click();
  await wait(pane(desk).locator('.swatch[aria-label="Emerald"][aria-pressed="true"]'));
  await wait(pane(desk).locator('.pane-body'));
  await shot(desk, 'desktop-list-settings');
  await pane(desk).getByRole('button', { name: 'Close' }).click();
  const colour = await side(desk, 'Launch').locator('svg').first().evaluate((svg) => svg.style.color);
  if (colour !== 'rgb(76, 195, 142)') throw new Error(`its icon is ${colour}`);
  await menu(desk, 'Garden', 'Archive');
  await until(() => sideNames(desk), ['Office', 'Launch', 'House'], 'with one archived');
  await desk.getByRole('button', { name: 'Lists put away' }).click();
  await wait(pane(desk).locator('.pane-body'));
  await shot(desk, 'desktop-archived');
  await pane(desk).getByRole('button', { name: 'Restore' }).click();
  await wait(pane(desk).getByText('Nothing here.'));
  await pane(desk).getByRole('button', { name: 'Close' }).click();
  await until(() => sideNames(desk), ['Office', 'Launch', 'House', 'Garden'], 'with it restored');
  step('a list has a colour and an icon, and is archived and restored');

  // The outline.
  await side(desk, 'Launch').locator('.side-item').click();
  await wait(desk.getByRole('heading', { name: 'Launch', level: 1 }));
  const main = desk.locator('.outline form.add input').first();
  for (const text of ['Ship it', 'Write the notes', 'Tell people']) {
    await main.fill(text);
    await main.press('Enter');
    await wait(task(desk, text));
  }
  await until(() => outline(desk), ['Tell people', 'Write the notes', 'Ship it'], 'the outline');
  await menu(desk, 'Write the notes', 'Add one below');
  await desk.getByLabel('Add a task below Write the notes').fill('Check the notes');
  await desk.getByLabel('Add a task below Write the notes').press('Enter');
  await wait(task(desk, 'Check the notes'));
  await desk.keyboard.press('Escape');
  await menu(desk, 'Ship it', 'Add a subtask');
  await desk.getByLabel('Add a subtask to Ship it').fill('Build');
  await desk.getByLabel('Add a subtask to Ship it').press('Enter');
  await wait(task(desk, 'Build'));
  await desk.keyboard.press('Escape');
  await until(
    () => outline(desk),
    ['Tell people', 'Write the notes', 'Check the notes', 'Ship it', '-Build'],
    'with tasks added below and inside',
  );
  // Under the one above, by pulling it a level in.
  await dragTo(desk, task(desk, 'Check the notes'), task(desk, 'Ship it'), {
    dx: 40,
    at: 0.1,
    half: () => shot(desk, 'desktop-outline-dragging'),
  });
  await until(
    () => outline(desk),
    ['Tell people', 'Write the notes', '-Check the notes', 'Ship it', '-Build'],
    'nested by dragging',
  );
  await dragTo(desk, task(desk, 'Tell people'), side(desk, 'House'));
  await until(
    () => outline(desk),
    ['Write the notes', '-Check the notes', 'Ship it', '-Build'],
    'with one dragged to another list',
  );
  step('tasks are added beside others, nested by dragging, and dropped on a list');

  await menu(desk, 'Write the notes', 'Rename');
  await desk.getByLabel('Rename Write the notes').fill('Write the release notes');
  await desk.keyboard.press('Enter');
  await wait(task(desk, 'Write the release notes'));
  await desk.getByRole('button', { name: 'Options', exact: true }).click();
  await desk.getByRole('menuitem', { name: 'Fold all', exact: true }).click();
  await until(() => outline(desk), ['Write the release notes', 'Ship it'], 'folded');
  await desk.getByRole('button', { name: 'Options', exact: true }).click();
  await desk.getByRole('menuitem', { name: 'Unfold all', exact: true }).click();
  await menu(desk, 'Build', 'Cancel');
  await until(
    () => outline(desk),
    ['Write the release notes', '-Check the notes', 'Ship it'],
    'with one cancelled',
  );
  await desk.getByRole('button', { name: 'Show finished' }).click();
  await menu(desk, 'Build', 'Reinstate');
  await desk.getByRole('button', { name: 'Hide finished' }).click();
  await wait(task(desk, 'Build'));
  await shot(desk, 'desktop-list-outline');
  step('a task is renamed in place, folded, cancelled and reinstated');

  // The board.
  const views = desk.getByRole('group', { name: 'View' });
  await views.getByRole('button', { name: 'Board' }).click();
  await wait(desk.locator('.column').first());
  const columns = () => desk.locator('.column h2').allInnerTexts();
  const usual = await columns();
  await desk.getByRole('button', { name: 'Add a column' }).click();
  await named(desk, 'Review', 'Add');
  await until(columns, [...usual, 'Review'], 'the columns');
  await menu(desk, 'Review', 'Rename');
  await named(desk, 'Checking', 'Rename');
  await menu(desk, 'Checking', 'Move left');
  await until(columns, [...usual.slice(0, -1), 'Checking', usual.at(-1)], 'a column moved');
  const column = (name) => desk.getByRole('region', { name, exact: true });
  await dragTo(desk, task(desk, 'Write the release notes'), column('In progress').locator('.add'), { at: 0.2 });
  await until(() => cards(desk, 'In progress'), ['Write the release notes'], 'a card dragged');
  await menu(desk, 'Write the release notes', 'Move to Checking');
  await until(() => cards(desk, 'Checking'), ['Write the release notes'], 'a card moved');
  const card = desk.locator('.card', { hasText: 'Write the release notes' });
  await card.locator('.card-fold').click();
  await card.getByRole('checkbox', { name: 'Complete Check the notes' }).click();
  await wait(card.getByText('1 of 1 done'));
  await shot(desk, 'desktop-board-columns');
  await menu(desk, 'Checking', 'What goes in it');
  await wait(pane(desk).locator('.pane-body'));
  await shot(desk, 'desktop-column-rules');
  await pane(desk).getByRole('button', { name: 'Cancel' }).click();
  await menu(desk, 'Checking', 'Delete');
  await pane(desk).getByRole('button', { name: 'Delete' }).click();
  await until(columns, usual, 'with it deleted');
  step('columns are added, renamed, moved and deleted, and cards show subtasks');

  // The matrix.
  await views.getByRole('button', { name: 'Matrix' }).click();
  await dragTo(desk, task(desk, 'Ship it'), column('Do now').locator('.cards'));
  await until(() => cards(desk, 'Do now'), ['Ship it'], 'placed by dragging');
  await menu(desk, 'Write the release notes', 'Schedule');
  await until(() => cards(desk, 'Schedule'), ['Write the release notes'], 'placed from its menu');
  await shot(desk, 'desktop-matrix');
  step('tasks are placed on the matrix');

  // A filter.
  await call(desk, 'task.add', { text: 'Ring the printer #calls', listId: null });
  await desk.getByRole('button', { name: 'New list or folder' }).click();
  await desk.getByRole('menuitem', { name: 'New filter', exact: true }).click();
  await pane(desk).getByLabel('Name').fill('Calls');
  await pane(desk).getByRole('button', { name: 'Add a rule' }).click();
  await pane(desk).getByPlaceholder('Tag').fill('calls');
  await wait(pane(desk).getByText('1 now'));
  await shot(desk, 'desktop-filter-rules');
  await pane(desk).getByRole('button', { name: 'Save' }).click();
  await wait(desk.getByRole('heading', { name: 'Calls', level: 1 }));
  await wait(task(desk, 'Ring the printer'));
  step('a filter list is made from rules');

  // A branch out as a list, and back to a task.
  await side(desk, 'Launch').locator('.side-item').click();
  await desk.getByRole('group', { name: 'View' }).getByRole('button', { name: 'Outline' }).click().catch(() => {});
  await menu(desk, 'Ship it', 'Take out as a list');
  await wait(desk.getByRole('heading', { name: 'Ship it', level: 1 }));
  await until(() => outline(desk), ['Build'], 'the new list');
  await menu(desk, 'Ship it', 'Turn into a task');
  await wait(desk.getByText('Ship it is now a task in the Inbox'));
  step('a task becomes a list, and a list a task');

  // The same on a phone.
  const phone = await signIn(PHONE, { hasTouch: true, isMobile: true });
  await phone.getByRole('button', { name: 'Lists', exact: true }).click();
  await wait(side(phone, 'Office'));
  await shot(phone, 'phone-lists-folders');
  await menu(phone, 'House', 'List settings');
  await wait(pane(phone).locator('.pane-body'));
  await shot(phone, 'phone-list-settings');
  await pane(phone).getByRole('button', { name: 'Close' }).click();
  await side(phone, 'Launch').locator('.side-item').click();
  await wait(task(phone, 'Write the release notes'));
  await shot(phone, 'phone-list-outline');
  const phoneViews = phone.getByRole('group', { name: 'View' });
  await phoneViews.getByRole('button', { name: 'Board' }).click();
  await wait(task(phone, 'Write the release notes'));
  await shot(phone, 'phone-board');
  await phoneViews.getByRole('button', { name: 'Matrix' }).click();
  await wait(task(phone, 'Write the release notes'));
  await shot(phone, 'phone-matrix');
  const wide = await phone.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  if (wide) throw new Error('the phone scrolls sideways');
  step('the phone has them all, and no wider than its screen');

  // Shared with someone else.
  await menu(desk, 'House', 'Share');
  await pane(desk).getByRole('button', { name: 'Make an invite link' }).click();
  const link = await pane(desk).getByLabel('Invite link').inputValue();
  await shot(desk, 'desktop-invite');
  const other = await signUp(DESKTOP, {}, someone());
  await other.getByRole('button', { name: 'New list or folder' }).click();
  await other.getByRole('menuitem', { name: 'Join a shared list', exact: true }).click();
  await named(other, link, 'Join');
  await wait(other.getByRole('heading', { name: 'House', level: 1 }));
  await wait(task(other, 'Tell people'));
  await other.getByRole('checkbox', { name: 'Complete Tell people' }).click();
  await pane(desk).getByRole('button', { name: 'Close' }).click();
  await side(desk, 'House').locator('.side-item').click();
  await wait(desk.getByText('Everything here is done.'));
  await menu(desk, 'House', 'People');
  await wait(pane(desk).getByRole('button', { name: /^Remove/ }));
  await shot(desk, 'desktop-people');
  await pane(desk).getByRole('button', { name: /^Remove/ }).click();
  await wait(pane(desk).getByRole('button', { name: /^Remove/ }), { state: 'detached' });
  // Nothing tells the other browser at once: its next sync does.
  await other.locator('.account').getByRole('button', { name: /@example/ }).click();
  await other.getByRole('menuitem', { name: 'Sync now' }).click();
  await wait(side(other, 'House'), { state: 'detached' });
  step('a list is shared: joined, worked on by both, and someone removed');
});
