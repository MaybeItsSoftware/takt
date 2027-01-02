// The account: its devices, its password, a server of one's own, and leaving.
import { APP, DESKTOP, PHONE, run, shot, step, until, wait } from './harness.mjs';

const settings = (page) => page.goto(new URL('/settings/account', page.url()).href);

await run(async ({ signUp, signIn, browser, email, password }) => {
  const desk = await signUp(DESKTOP);
  const phone = await signIn(PHONE);
  await settings(desk);
  await until(() => desk.locator('.people li').count(), 2, 'the devices');
  await wait(desk.locator('.people').getByText('This browser'));
  await shot(desk, 'desktop-account');
  await settings(phone);
  await wait(phone.locator('.people').getByText('This browser'));
  await shot(phone, 'phone-account');
  await phone.getByRole('button', { name: 'Sync now' }).click();
  await wait(phone.getByText('Synced', { exact: true }));
  step('the account has both browsers');

  await desk.getByRole('button', { name: 'Change password' }).click();
  await desk.getByLabel('New password').fill(`${password}-changed`);
  await desk.locator('dialog[open]').getByRole('button', { name: 'Change', exact: true }).click();
  await wait(desk.getByText('Password changed'));
  await phone.getByRole('button', { name: 'Sign out' }).click();
  const fields = async (page, word) => {
    await page.getByLabel('Email address').fill(email);
    await page.getByLabel('Password').fill(word);
    await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  };
  await wait(phone.getByLabel('Email address'));
  await fields(phone, password);
  await wait(phone.getByRole('alert'));
  await fields(phone, `${password}-changed`);
  await wait(phone.getByText('Signed in as'));
  step('a new password is the one that works');

  // Nobody's server: it is asked, and Takt's comes back.
  const other = await (await browser.newContext({ viewport: DESKTOP })).newPage();
  await other.goto(APP);
  await other.getByRole('button', { name: 'Use your own server' }).click();
  await other.getByLabel('Sync server').fill('http://takt.example.com');
  await other.getByLabel('Sign-in server').fill('https://auth.example.com');
  await other.getByRole('button', { name: 'Use this server' }).click();
  await wait(other.getByText('have to start with https://'));
  await shot(other, 'desktop-own-server');
  await other.getByLabel('Sync server').fill('http://127.0.0.1:58080/');
  await other.getByLabel('Sign-in server').fill('http://127.0.0.1:59999');
  const asked = other.waitForRequest((request) => request.url().startsWith('http://127.0.0.1:59999/'));
  await other.getByRole('button', { name: 'Use this server' }).click();
  await wait(other.getByRole('button', { name: 'Syncing with 127.0.0.1:58080' }));
  await fields(other, `${password}-changed`);
  await asked;
  await wait(other.locator('form.add input').first());
  await settings(other);
  await wait(other.getByText('127.0.0.1:58080'));
  await other.getByRole('button', { name: 'Sign out' }).click();
  await other.getByRole('button', { name: 'Syncing with 127.0.0.1:58080' }).click();
  await other.getByRole('button', { name: 'Use Takt’s server' }).click();
  await wait(other.getByRole('button', { name: 'Use your own server' }));
  await shot(other, 'desktop-sign-in');
  const apple = other.waitForRequest((request) => request.url().includes('provider=apple'));
  await other.getByRole('button', { name: 'Continue with Apple' }).click();
  const sent = new URL((await apple).url());
  if (sent.searchParams.get('redirect_to') !== `${APP}/`) throw new Error(sent.href);
  step('another server is used when asked for, and Apple is asked as Google is');

  await desk.getByRole('button', { name: 'Delete account' }).click();
  await shot(desk, 'desktop-delete-account');
  await desk.locator('dialog[open]').getByRole('button', { name: 'Delete account' }).click();
  await wait(desk.getByLabel('Email address'));
  await fields(desk, `${password}-changed`);
  await wait(desk.getByRole('alert'));
  const left = await desk.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    const names = [];
    for await (const name of root.keys()) names.push(name);
    return names;
  });
  step(`the account is deleted, and nothing opens it again (${left.length} files left)`);
});
