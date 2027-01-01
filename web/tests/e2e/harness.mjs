// What the browser tests share: a new account on the local stack (dev/up.sh
// and `npm run dev`), signed in at whatever widths a test asks for.
// SHOTS=<folder> also saves screenshots.
import { chromium } from 'playwright';

export const APP = `http://localhost:${process.env.TAKT_WEB_PORT ?? 5173}`;
const MAIL = 'http://localhost:58025';
const PASSWORD = 'only-for-this-machine-1';
export const DESKTOP = { width: 1280, height: 800 };
export const PHONE = { width: 390, height: 844 };

export const step = (text) => console.log(`ok  ${text}`);
export const shot = async (page, name) => {
  if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/${name}.png` });
};
export const task = (page, title) => page.locator('[data-task]', { hasText: title }).first();
/** Calls the engine as the page does: the dev server serves the page's own
 * module, so this is its worker. For setting up, not for what is tested. */
export const call = (page, method, args = null) =>
  page.evaluate(
    async ([method, args]) => (await import('/src/client.ts')).call(method, args),
    [method, args],
  );

export const wait = (locator, options) => locator.waitFor({ timeout: 60000, ...options });
/** Picks from a thing's own menu. */
export const menu = async (page, title, item) => {
  await page.getByRole('button', { name: `Options for ${title}`, exact: true }).first().click();
  await page.getByRole('menuitem', { name: item, exact: true }).click();
};
/** Waits until `read()` says what is wanted. */
export const until = async (read, wanted, what) => {
  let now;
  for (let i = 0; i < 120; i++) {
    now = JSON.stringify(await read());
    if (now === JSON.stringify(wanted)) return;
    await new Promise((done) => setTimeout(done, 250));
  }
  throw new Error(`${what}: ${now}, not ${JSON.stringify(wanted)}`);
};
/** Drags by mouse, from one place on the page to another. */
export const dragTo = async (page, from, to, { dx = 0, at = 0.5, half } = {}) => {
  await from.scrollIntoViewIfNeeded();
  const start = await from.boundingBox();
  const end = await to.boundingBox();
  const x = start.x + Math.min(120, start.width / 3);
  await page.mouse.move(x, start.y + Math.min(14, start.height / 2));
  await page.mouse.down();
  await page.mouse.move(x + 4, start.y + 24, { steps: 3 });
  const goal = { x: dx ? x + dx : end.x + end.width / 3, y: end.y + end.height * at };
  await page.mouse.move(goal.x, goal.y, { steps: 10 });
  await page.waitForTimeout(150);
  await half?.();
  await page.mouse.up();
};

/** Runs `test({ signUp, signIn, browser })` and fails the process if it, or
 * any page, throws. `signUp(viewport)` makes the account; `signIn(viewport)`
 * opens it in another browser. Both take extra context options, and another
 * address (`someone()`) for a second account. */
export async function run(test, app = APP) {
  const errors = [];
  const someone = () => `e2e-${Date.now()}-${Math.floor(Math.random() * 1e6)}@example.com`;
  const own = someone();
  const browser = await chromium.launch();
  const open = async (viewport, options) => {
    const context = await browser.newContext({ viewport, ...options });
    const page = await context.newPage();
    page.setDefaultTimeout(30000);
    page.on('pageerror', (error) => errors.push(error.message));
    await page.goto(app);
    return page;
  };
  const signUp = async (viewport = DESKTOP, options = {}, email = own) => {
    const page = await open(viewport, options);
    await page.getByRole('button', { name: 'Create an account' }).click();
    await page.getByLabel('Email address').fill(email);
    await page.getByLabel('Password').fill(PASSWORD);
    await page.getByRole('button', { name: 'Create an account' }).click();
    await page.getByText('for a link to confirm').waitFor();
    let link;
    for (let i = 0; i < 60 && !link; i++) {
      const found = await (await fetch(`${MAIL}/api/v1/search?query=to:${email}`)).json();
      if (found.messages?.length) {
        const mail = await (await fetch(`${MAIL}/api/v1/message/${found.messages[0].ID}`)).json();
        link = mail.Text.match(/https?:\/\/localhost:59999\/[^\s)\]]+/)?.[0];
      }
      if (!link) await new Promise((done) => setTimeout(done, 500));
    }
    if (!link) throw new Error('no confirmation email arrived');
    await page.goto(link);
    await page.locator('form.add input').first().waitFor();
    return page;
  };
  const signIn = async (viewport = PHONE, options = {}, email = own) => {
    const page = await open(viewport, options);
    await page.getByLabel('Email address').fill(email);
    await page.getByLabel('Password').fill(PASSWORD);
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
    await page.locator('form.add input').first().waitFor();
    return page;
  };
  try {
    await test({ signUp, signIn, someone, browser, email: own, password: PASSWORD });
    if (errors.length) throw new Error(errors.join('\n'));
    console.log('PASS');
  } catch (error) {
    console.error('FAIL', error.stack, errors);
    for (const context of browser.contexts()) {
      for (const page of context.pages()) {
        console.error(page.url(), (await page.locator('body').innerText()).slice(0, 900));
      }
    }
    process.exitCode = 1;
  } finally {
    await browser.close();
  }
}
