// Two browsers, one account, against the local stack (dev/up.sh and `npm run dev`):
// what one writes the other must show, and back again.
// SHOTS=<folder> also saves screenshots at desktop and phone widths.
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
const add = async (page, title, shown = title) => {
  const box = page.locator('form.add input').first();
  await box.fill(title);
  await box.press('Enter');
  await task(page, shown).waitFor();
};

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
  step('signed up and confirmed by email');

  await add(first, 'Written in the first browser');
  await add(first, 'Book the room 45m #society !1', 'Book the room');
  step('added tasks on Today');

  const second = await client('second', { width: 390, height: 844 });
  await second.getByRole('heading', { name: 'Sign in' }).waitFor();
  await shot(second, 'phone-sign-in');
  await second.getByLabel('Email address').fill(email);
  await second.getByLabel('Password').fill(password);
  await second.getByRole('button', { name: 'Sign in', exact: true }).click();
  await task(second, 'Written in the first browser').waitFor();
  step('second browser received the first one’s tasks');

  await add(second, 'Written on the phone');
  // Sent on its own, and heard of by long poll: nothing to press.
  await task(first, 'Written on the phone').waitFor({ timeout: 60000 });
  step('first browser received the phone’s task');

  await second.getByRole('checkbox', { name: 'Complete Written in the first browser' }).click();
  await first
    .getByRole('checkbox', { name: 'Complete Written in the first browser' })
    .waitFor({ state: 'detached', timeout: 60000 });
  step('completion on the phone reached the first browser');

  await shot(first, 'desktop-today');
  await shot(second, 'phone-today');
  await task(first, 'Book the room').locator('.row-open').click();
  await first.waitForTimeout(1500);
  await shot(first, 'desktop-details');
  await first.goto(`${APP}/today`);
  await task(first, 'Book the room').waitFor();
  step('tasks survive a reload');
  await first.getByRole('button', { name: 'Everything' }).click();
  await task(first, 'Written on the phone').waitFor();
  await shot(first, 'desktop-outline');
  await first.getByText('Board', { exact: true }).click();
  const card = first.getByPlaceholder('Add a card').first();
  await card.fill('A card made on the board');
  await card.press('Enter');
  await task(first, 'A card made on the board').waitFor();
  step('added a card on the board');
  await shot(first, 'desktop-board');
  await second.getByRole('button', { name: 'Lists', exact: true }).click();
  await second.waitForTimeout(500);
  await shot(second, 'phone-lists');

  if (errors.length) throw new Error(errors.join('\n'));
  console.log('PASS');
} catch (error) {
  console.error('FAIL', error.message, errors);
  for (const context of browser.contexts()) {
    for (const page of context.pages()) {
      console.error(page.url(), (await page.locator('body').innerText()).slice(0, 400));
    }
  }
  process.exitCode = 1;
} finally {
  await browser.close();
}
