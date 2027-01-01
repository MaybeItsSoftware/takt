// The built page, opened again with no connection: its own files, and the
// tasks, are all in the browser. Builds and serves it itself, since the dev
// server's page isn't the one that is kept.
import { spawn, spawnSync } from 'node:child_process';
import { task, wait, run, step } from './harness.mjs';

const web = new URL('../..', import.meta.url).pathname;
const PORT = 5178;
const OUT = 'node_modules/.offline-test';
const built = spawnSync(
  'npx',
  ['vite', 'build', '--mode', 'development', '--outDir', OUT, '--emptyOutDir'],
  { cwd: web, encoding: 'utf8' },
);
if (built.status !== 0) throw new Error(built.stderr);
const served = spawn(
  process.execPath,
  ['node_modules/vite/bin/vite.js', 'preview', '--outDir', OUT, '--port', String(PORT)],
  { cwd: web, stdio: 'ignore' },
);
const site = `http://localhost:${PORT}`;
try {
  for (let i = 0; i < 100; i++) {
    if (await fetch(site).then((answer) => answer.ok, () => false)) break;
    await new Promise((done) => setTimeout(done, 100));
  }
  await run(async ({ signUp }) => {
    const page = await signUp();
    const line = page.locator('.content form.add input').first();
    await line.fill('Kept here');
    await line.press('Enter');
    await wait(task(page, 'Kept here'));
    await page.evaluate(() => navigator.serviceWorker.ready);
    await page.reload();
    await wait(task(page, 'Kept here'));
    await page.context().setOffline(true);
    // Gone altogether, not only unreachable from this page.
    served.kill();
    await page.reload();
    await wait(task(page, 'Kept here'));
    await page.goto(`${site}/search`);
    await page.getByLabel('Search tasks and notes').fill('Kept');
    await wait(task(page, 'Kept here'));
    await page.goto(`${site}/today?add`);
    await page.getByRole('dialog', { name: 'Add a task' }).getByLabel('Title').fill('Added away');
    await page.keyboard.press('Enter');
    await wait(task(page, 'Added away'));
    await wait(page.getByText('Offline. Changes are kept here.'));
    await page.reload();
    await wait(task(page, 'Added away'));
    step('opens, searches and adds with no connection and no server');
    await page.context().setOffline(false);
    await wait(page.getByText('Offline. Changes are kept here.'), { state: 'detached' });
    step('and sends what was added once there is one');
  }, site);
} finally {
  served.kill();
}
