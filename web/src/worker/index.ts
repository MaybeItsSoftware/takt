// The worker every tab runs. One tab's worker at a time holds the workspace
// (its files can only be open once, and one outbox needs one sender); it is
// whichever has the lock. The others pass their calls to it over a channel,
// and take over when it closes.

import type { Server } from '../server';
import { Refusal, OPENING, type Call, type News, type Reply } from '../shared';
import { Auth } from './auth';
import { Engine } from './engine';
import engineUrl from './engine.wasm?url';
import { closeFiles, openFiles, removeFiles } from './files';
import { BrowserStore } from './store';
import { Keeper } from './sync';

declare const __BUILT_AT__: number;

/** Given by the page (client.ts). */
const SERVER = JSON.parse(self.name) as Server;
const SESSION_ID = crypto.randomUUID();

type Note =
  | { to: 'leader'; from: string; call: Call }
  | { to: string; reply: Reply }
  | { to: 'all'; news: News }
  | { to: 'all'; leader: number }
  | { to: 'leader'; hello: string; builtAt: number };

const tabs = new BroadcastChannel('takt');
const page = self as unknown as {
  postMessage(message: unknown): void;
  onmessage: ((event: MessageEvent) => void) | null;
};

let keeper: Keeper | null = null;
let leaderKnown = false;
/** Calls not yet answered by the tab that holds the workspace. */
const waiting = new Map<number, Call>();
/** Each tab in front, so the long poll rests when none is. */
const inFront = new Set<string>();

function note(message: Note): void {
  tabs.postMessage(message);
}

function tellAll(news: News): void {
  page.postMessage(news);
  note({ to: 'all', news });
}

const phone = () => /Android|iPhone|iPod/.test(navigator.userAgent);

function browserName(): string {
  const agent = navigator.userAgent;
  const browser = /Edg\//.test(agent)
    ? 'Edge'
    : /Firefox\//.test(agent)
      ? 'Firefox'
      : /Chrome\//.test(agent)
        ? 'Chrome'
        : /Safari\//.test(agent)
          ? 'Safari'
          : 'Browser';
  const system = /iPhone|iPad|iPod/.test(agent)
    ? 'iOS'
    : /Android/.test(agent)
      ? 'Android'
      : /Mac OS X/.test(agent)
        ? 'Mac'
        : /Windows/.test(agent)
          ? 'Windows'
          : /Linux/.test(agent)
            ? 'Linux'
            : '';
  return system ? `${browser} on ${system}` : browser;
}

async function answer(from: string, call: Call): Promise<Reply> {
  try {
    if (!keeper) throw new Refusal('notOpen', 'Takt is still opening.');
    return { id: call.id, ok: (await handle(keeper, from, call)) ?? null };
  } catch (error) {
    const refusal =
      error instanceof Refusal
        ? error
        : new Refusal('failed', error instanceof Error ? error.message : String(error));
    return { id: call.id, error: { code: refusal.code, message: refusal.message } };
  }
}

const auth = new Auth(SERVER.auth, SERVER.key);

async function handle(keeper: Keeper, from: string, { method, args }: Call): Promise<unknown> {
  const given = (args ?? {}) as Record<string, string>;
  switch (method) {
    case 'status':
      return keeper.current();
    case 'inFront':
      if (args) inFront.add(from);
      else inFront.delete(from);
      return keeper.setForeground(inFront.size > 0);
    case 'sync':
      return keeper.sync();
    case 'auth.signIn':
      return keeper.signedIn(await auth.signIn(given.email, given.password));
    case 'auth.signUp': {
      const session = await auth.signUp(
        given.email,
        given.password,
        given.redirect,
        given.challenge,
      );
      if (session) await keeper.signedIn(session);
      return session !== null;
    }
    case 'auth.recover':
      return auth.recover(given.email, given.redirect, given.challenge);
    case 'auth.exchange':
      return keeper.signedIn(
        await auth.exchange(given.code, given.verifier),
        given.purpose === 'recover',
      );
    case 'auth.setPassword':
      return keeper.setPassword(given.password);
    case 'account.get':
      return keeper.account();
    case 'account.delete':
      return keeper.deleteAccount();
    case 'auth.signOut':
      return keeper.signOut(Boolean(given.losing));
    default:
      if (/^(google|outside)\./.test(method)) return keeper.outside(method, args as never);
      return keeper.ask(method, args);
  }
}

async function lead(): Promise<void> {
  const compiled = WebAssembly.compileStreaming(fetch(engineUrl));
  // Waited for where it is used; a failure there is shown as one.
  compiled.catch(() => undefined);
  const mine = new Keeper({
    syncUrl: SERVER.sync,
    auth,
    store: new BrowserStore(),
    openEngine: async (account, options) =>
      Engine.open(await compiled, await openFiles(account), options),
    closeEngine: (engine) => closeFiles(engine.files),
    removeFiles,
    deviceName: browserName,
    deviceKind: () => (phone() ? 'phone' : 'laptop'),
    tell: tellAll,
  });
  try {
    await mine.begin();
  } catch (error) {
    console.error('takt: the workspace couldn’t be opened', error);
    tellAll({
      news: 'status',
      status: {
        ...OPENING,
        phase: 'failed',
        problem: 'Takt couldn’t open here. Reload to try again.',
      },
    });
    return;
  }
  keeper = mine;
  leaderKnown = true;
  note({ to: 'all', leader: __BUILT_AT__ });
  tellAll({ news: 'status', status: mine.current() });
  for (const call of waiting.values()) void answer(SESSION_ID, call).then(settle);
}

function settle(reply: Reply): void {
  if (!waiting.delete(reply.id)) return;
  page.postMessage(reply);
}

self.addEventListener('online', () => void keeper?.sync());

page.onmessage = ({ data: call }: MessageEvent<Call>) => {
  waiting.set(call.id, call);
  if (keeper) void answer(SESSION_ID, call).then(settle);
  else if (leaderKnown) note({ to: 'leader', from: SESSION_ID, call });
};

tabs.onmessage = ({ data }: MessageEvent<Note>) => {
  if ('reply' in data) {
    if (data.to === SESSION_ID) settle(data.reply);
  } else if ('news' in data) {
    page.postMessage(data.news);
  } else if ('leader' in data) {
    const first = !leaderKnown;
    leaderKnown = true;
    for (const call of [...waiting.values()]) {
      // A write the last holder may or may not have made before it closed
      // must not be made twice; a read can simply be asked again.
      if (first || call.method.startsWith('view.') || call.method === 'status') {
        note({ to: 'leader', from: SESSION_ID, call });
      } else {
        settle({
          id: call.id,
          error: { code: 'moved', message: 'That may not have been saved. Check, then try again.' },
        });
      }
    }
  } else if (keeper) {
    if ('call' in data) {
      void answer(data.from, data.call).then((reply) => note({ to: data.from, reply }));
    } else if (data.builtAt > __BUILT_AT__) {
      // The database may be about to be brought up to a schema this build
      // doesn't know, so let go of it.
      const old = keeper;
      keeper = null;
      leaderKnown = false;
      void old
        .sync()
        .catch(() => undefined)
        .then(() => {
          old.close();
          page.postMessage({ news: 'outdated' } satisfies News);
          release?.();
        });
    } else {
      note({ to: 'all', leader: __BUILT_AT__ });
    }
  }
};

let release: (() => void) | undefined;
void navigator.locks.request('takt-workspace', async () => {
  await lead();
  await new Promise<void>((resolve) => {
    release = resolve;
  });
});
note({ to: 'leader', hello: SESSION_ID, builtAt: __BUILT_AT__ });
