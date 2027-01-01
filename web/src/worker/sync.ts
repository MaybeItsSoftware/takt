// Holds the account's workspace and keeps it in step with the sync server.
//
// This is the Mac's desktop/src/sync/mod.rs for a browser: who is signed in,
// the cycle (docs/sync.md, "A client sync cycle"), and when to run one. The
// core makes every body and applies every page; this carries them.

import { Refusal, OPENING, type News, type Status } from '../shared';
import { Unreachable, type Auth, type Session } from './auth';
import type { EngineOptions } from './engine';
import type { Files } from './files';
import { checkvistLists, importCheckvist } from './checkvist';
import { Calendars, type Grant } from './google';
import { share } from './sharing';
import type { Saved, Store } from './store';

/** What of the engine this uses, so a test can hand it one of its own. */
export interface EngineLike {
  readonly files: Files;
  call<T = unknown>(method: string, args?: unknown): T;
  start(options?: EngineOptions): Promise<void>;
}

export interface Hosts {
  syncUrl: string;
  auth: Auth;
  store: Store;
  openEngine(account: string, options: EngineOptions): Promise<EngineLike>;
  closeEngine(engine: EngineLike): void;
  removeFiles(account: string): Promise<void>;
  deviceName(): string;
  deviceKind(): string;
  tell(news: News): void;
}

interface SyncState {
  ready: boolean;
  deviceId: string | null;
  cursor: number;
  needsSnapshot: boolean;
  recording: boolean;
  unsentSeq: number | null;
}

const PULL_PAGE = 1000;
/** How long writes are left to settle before they are sent. Shorter than the
 * apps' two seconds: a tab can be closed at any moment. */
const QUIET = 700;
/** A cycle at least this often, whatever the long poll says. */
const EVERY = 5 * 60_000;
const PASSES_EVERY = 30_000;
const SUBSCRIPTION_RECHECK = 60 * 60_000;
const NEEDS_SUBSCRIPTION =
  'Hosted sync needs Takt Sync (£1 a year). Subscribe in the iPhone or Android app, then try again here.';

class Unauthorised extends Error {}
class Unsubscribed extends Error {}
class Stopped extends Error {}

const zone = () => Intl.DateTimeFormat().resolvedOptions().timeZone || 'Etc/UTC';

export class Keeper {
  private status: Status = OPENING;
  private saved: Saved = { session: null, email: null, account: null };
  private engine: EngineLike | null = null;
  private engineZone = '';
  /** Bumped on signing in or out: what an older run was doing is dropped. */
  private run = 0;
  private cycling: Promise<void> | null = null;
  private again = false;
  private failures = 0;
  private foreground = true;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private ticker: ReturnType<typeof setInterval> | undefined;
  private poll: AbortController | null = null;
  private refreshing: Promise<Session> | null = null;
  /** Whether the block this browser started is running now. */
  private timing = false;

  constructor(private readonly hosts: Hosts) {}

  current(): Status {
    return this.status;
  }

  private show(change: Partial<Status>): void {
    const next = { ...this.status, ...change };
    if (JSON.stringify(next) === JSON.stringify(this.status)) return;
    this.status = next;
    this.hosts.tell({ news: 'status', status: next });
  }

  // Who is signed in.

  async begin(): Promise<void> {
    this.saved = await this.hosts.store.load();
    if (this.saved.account && this.saved.session) {
      await this.open(this.saved.account);
    } else {
      this.show({
        phase: this.saved.account ? 'sessionEnded' : 'signedOut',
        email: this.saved.email,
      });
    }
  }

  private async open(account: string): Promise<void> {
    const run = ++this.run;
    this.engineZone = zone();
    const engine = await this.hosts.openEngine(account, {
      zone: this.engineZone,
      deviceKind: this.hosts.deviceKind(),
    });
    if (run !== this.run) return this.hosts.closeEngine(engine);
    this.engine = engine;
    const state = this.state();
    this.show({
      phase: 'syncing',
      problem: null,
      email: this.saved.email,
      ready: state.ready,
      unsent: this.unsent(state),
      lasting: engine.files.lasting,
    });
    this.hosts.tell({ news: 'changed' });
    this.ticker = setInterval(() => void this.tick(), PASSES_EVERY);
    void this.sync();
  }

  async signedIn(session: Session, choosePassword = false): Promise<void> {
    if (this.engine && this.saved.account === session.userId) {
      // A reset link opened while still signed in.
      await this.keep({ ...this.saved, session, email: session.email });
      this.show({ choosePassword });
      return;
    }
    this.close();
    await this.keep({ session, email: session.email, account: session.userId });
    this.show({ choosePassword });
    await this.open(session.userId);
  }

  private async keep(saved: Saved): Promise<void> {
    this.saved = saved;
    await this.hosts.store.save(saved);
  }

  async setPassword(password: string): Promise<void> {
    await this.hosts.auth.setPassword(await this.token(), password);
    this.show({ choosePassword: false });
  }

  /** Leaves this browser as it was found. Refuses while it holds edits the
   * server hasn't got, unless told to lose them. */
  async signOut(losing: boolean): Promise<void> {
    if (this.engine && this.saved.session) {
      if (this.state().unsentSeq !== null) await this.sync();
      if (!losing && this.state().unsentSeq !== null) {
        throw new Refusal('unsent', 'Some changes haven’t reached your account yet.');
      }
      await this.request('POST', 'v1/sign-out', '{}').catch(() => undefined);
    } else if (!losing && this.saved.account) {
      // The session ended by itself, so what is here can't be sent.
      throw new Refusal('unsent', 'Changes made here since may not have reached your account.');
    }
    const { account, session } = this.saved;
    this.close();
    if (session) await this.hosts.auth.signOut(session.accessToken);
    if (account) await this.hosts.removeFiles(account);
    await this.keep({ session: null, email: null, account: null });
    this.show({ ...OPENING, phase: 'signedOut' });
  }

  /** The account as the server has it: its devices, and what it has bought. */
  async account(): Promise<unknown> {
    return JSON.parse(await this.request('GET', 'v1/account'));
  }

  /** Deletes the account at the server, then everything kept here. */
  async deleteAccount(): Promise<void> {
    await this.request('POST', 'v1/account/delete', '{}');
    const { account } = this.saved;
    this.close();
    if (account) await this.hosts.removeFiles(account);
    await this.keep({ session: null, email: null, account: null });
    this.show({ ...OPENING, phase: 'signedOut' });
  }

  /** The auth server won't renew the session. What is here stays, and goes
   * on once the same account signs in again. */
  private async ended(): Promise<void> {
    this.close();
    await this.keep({ ...this.saved, session: null });
    this.show({ phase: 'sessionEnded', ready: false, problem: null });
  }

  close(): void {
    this.run += 1;
    clearTimeout(this.timer);
    clearInterval(this.ticker);
    this.poll?.abort();
    this.poll = null;
    this.cycling = null;
    this.again = false;
    this.failures = 0;
    this.timing = false;
    if (this.engine) this.hosts.closeEngine(this.engine);
    this.engine = null;
  }

  // The workspace.

  private held(): EngineLike {
    if (!this.engine) throw new Refusal('notOpen', 'Sign in first.');
    return this.engine;
  }

  private state(): SyncState {
    return this.held().call<SyncState>('sync.state');
  }

  /** The first snapshot queues rows nobody has typed: not worth a warning. */
  private unsent(state: SyncState): boolean {
    return state.unsentSeq !== null && !state.needsSnapshot;
  }

  private readonly calendars = new Calendars({
    engine: (method, args) => this.held().call(method, args),
    grant: () => this.saved.google ?? null,
    forget: () => this.keep({ ...this.saved, google: null }),
  });

  /** What needs another service asked: its own calls, from a page. */
  async outside(method: string, args: Record<string, unknown>): Promise<unknown> {
    const engine = <T>(name: string, given?: unknown) => this.held().call<T>(name, given);
    switch (method) {
      case 'google.state':
        return this.calendars.state();
      case 'google.connect':
        await this.keep({ ...this.saved, google: args as unknown as Grant });
        this.calendars.stale();
        void this.calendar();
        return null;
      case 'google.disconnect':
        await this.keep({ ...this.saved, google: null });
        this.calendars.stale();
        this.hosts.tell({ news: 'changed' });
        return null;
      case 'google.calendars':
        return this.calendars.list();
      case 'google.agenda':
        return this.calendars.agenda(args.fromMs as number, args.toMs as number);
      case 'google.save':
        await this.ask('calendar.save', args);
        this.calendars.stale();
        void this.calendar();
        return null;
      case 'outside.checkvist':
        return checkvistLists(engine, String(args.username), String(args.key));
      case 'outside.importCheckvist': {
        const made = await importCheckvist(
          engine,
          args as { token: string; id: string; name: string },
        );
        this.hosts.tell({ news: 'changed' });
        this.soon(QUIET);
        return made;
      }
      default:
        throw new Refusal('badCall', `no such call: ${method}`);
    }
  }

  /** The tasks and the calendar brought into step, when it is time. Only
   * from what the account says now: another device may have done it. */
  private async calendar(): Promise<void> {
    if (!this.engine || this.status.phase !== 'idle') return;
    try {
      const before = JSON.stringify(this.calendars.state());
      const changed = await this.calendars.pass();
      if (changed) this.soon(QUIET);
      if (changed || JSON.stringify(this.calendars.state()) !== before) {
        this.hosts.tell({ news: 'changed' });
      }
    } catch (error) {
      console.error('takt: the calendar couldn’t be brought into step', error);
    }
  }

  /** A read or a write from a page. */
  async ask(method: string, args: unknown): Promise<unknown> {
    if (method === 'open' || method.startsWith('sync.') || method.startsWith('space.')) {
      throw new Refusal('badCall', `${method} isn’t a page’s to call.`);
    }
    if (method.startsWith('share.')) return this.share(method, args);
    // A timer is one row that every device writes: start or change it only
    // from what the account says now, or two could end up running.
    if (method.startsWith('focus.')) {
      await this.sync();
      if (this.status.phase !== 'idle') {
        throw new Refusal(
          'offline',
          this.status.phase === 'needsSubscription'
            ? NEEDS_SUBSCRIPTION
            : 'Timers need a connection, so nothing was changed.',
        );
      }
    }
    const answer = await this.guarded(() => this.held().call(method, args));
    if (method === 'focus.start') {
      const { sessionId, queued } = answer as { sessionId: string; queued: boolean };
      if (!queued) await this.keep({ ...this.saved, timer: sessionId });
      this.timing ||= !queued;
    }
    if (!method.startsWith('view.')) {
      this.calendars.edited();
      this.show({ unsent: this.unsent(this.state()) });
      this.hosts.tell({ news: 'changed' });
      this.soon(QUIET);
    }
    return answer;
  }

  /** Sharing is between the server and everyone in the list, so it is done
   * there first, with what is here sent before and read again after. */
  private async share(method: string, args: unknown): Promise<unknown> {
    await this.sync();
    if (this.status.phase !== 'idle') {
      throw new Refusal(
        'offline',
        this.status.phase === 'needsSubscription'
          ? NEEDS_SUBSCRIPTION
          : 'Sharing needs a connection, so nothing was changed.',
      );
    }
    try {
      return await share(
        {
          server: this.hosts.syncUrl,
          engine: (name, given) => this.held().call(name, given),
          request: (verb, path, body) => this.request(verb, path, body),
        },
        method,
        args as Record<string, string>,
      );
    } catch (error) {
      if (error instanceof Unsubscribed) throw new Refusal('refused', NEEDS_SUBSCRIPTION);
      throw error;
    } finally {
      await this.sync();
      this.hosts.tell({ news: 'changed' });
    }
  }

  /** Runs a call on the engine, and starts it afresh if the call crashed it:
   * its memory can't be trusted after that, and the files can, since SQLite
   * undoes a commit that never finished. */
  private async guarded<T>(work: () => T): Promise<T> {
    try {
      return work();
    } catch (error) {
      if (error instanceof Refusal) throw error;
      console.error('takt: the engine stopped', error);
      await this.engine?.start();
      throw new Refusal('crashed', 'Something went wrong, and that wasn’t saved. Try again.');
    }
  }

  // When to sync.

  setForeground(foreground: boolean): void {
    if (this.foreground === foreground) return;
    this.foreground = foreground;
    if (!this.engine) return;
    if (foreground) {
      void this.tick();
    } else {
      this.poll?.abort();
    }
    // Coming back: news. Going away: the last edits, while there is time.
    void this.sync();
  }

  private soon(after: number): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.sync(), after);
  }

  /** Runs a cycle, or another once the one under way is done. */
  sync(): Promise<void> {
    if (!this.engine) return Promise.resolve();
    clearTimeout(this.timer);
    if (this.cycling) {
      this.again = true;
      return this.cycling;
    }
    const run = this.run;
    const cycling = (async () => {
      do {
        this.again = false;
        await this.attempt(run);
      } while (this.again && run === this.run);
    })().finally(() => {
      if (this.cycling === cycling) this.cycling = null;
    });
    this.cycling = cycling;
    return cycling;
  }

  private async attempt(run: number): Promise<void> {
    if (this.status.phase !== 'idle') this.show({ phase: 'syncing' });
    this.poll?.abort();
    try {
      const changed = await this.cycle(run);
      this.failures = 0;
      const state = this.state();
      this.show({ phase: 'idle', problem: null, ready: state.ready, unsent: this.unsent(state) });
      if (changed) this.hosts.tell({ news: 'changed' });
      // What was written while the cycle ran, or the workspace just made.
      this.soon(state.unsentSeq === null ? EVERY : QUIET);
      if (this.foreground) void this.listen(run);
      void this.calendar();
    } catch (error) {
      if (error instanceof Stopped || run !== this.run) return;
      if (error instanceof Unauthorised) return this.ended();
      if (error instanceof Unsubscribed) {
        this.show({ phase: 'needsSubscription', problem: NEEDS_SUBSCRIPTION });
        return this.soon(SUBSCRIPTION_RECHECK);
      }
      this.failures += 1;
      const offline = error instanceof Unreachable;
      const problem = error instanceof Error ? error.message : String(error);
      if (!offline) console.error('takt: a sync failed', error);
      this.show({ phase: offline ? 'offline' : 'failed', problem });
      const seconds = this.held().call<number>('sync.backoff', { failures: this.failures });
      this.soon(seconds * 1000);
    }
  }

  /** Waits for other devices' news with the server's long poll. */
  private async listen(run: number): Promise<void> {
    const poll = new AbortController();
    this.poll = poll;
    try {
      while (run === this.run && !poll.signal.aborted) {
        const path = `v1/changes?since=${this.state().cursor}&limit=1&wait=25`;
        const body = await this.request('GET', path, undefined, poll.signal);
        if (poll.signal.aborted || run !== this.run) return;
        if ((JSON.parse(body) as { rows: unknown[] }).rows.length > 0) return void this.sync();
      }
    } catch {
      // Aborted, or lost: a cycle finds out which, and says so if it matters.
      if (!poll.signal.aborted && run === this.run) this.soon(5_000);
    }
  }

  /** The passes the core leaves to an open app, and the clock: a day that
   * turned over, or a laptop that landed in another zone. */
  private async tick(): Promise<void> {
    if (!this.engine || !this.status.ready) return;
    // Not before this visit's first cycle: a habit or follow-up another
    // device has already dealt with would be dealt with again.
    if (this.status.phase !== 'idle') return;
    try {
      if (zone() !== this.engineZone && !this.cycling) {
        this.engineZone = zone();
        await this.engine.start({ zone: this.engineZone, deviceKind: this.hosts.deviceKind() });
      }
      const { changed } = await this.guarded(() =>
        this.held().call<{ changed: boolean }>('sync.passes'),
      );
      if (changed) this.soon(QUIET);
    } catch (error) {
      console.error('takt: the passes failed', error);
    }
    void this.calendar();
    // A cycle pulls first, then banks the running block's time.
    if (this.timing) void this.sync();
    // Even with nothing written, the minute moved: starts arrive, days turn.
    this.hosts.tell({ news: 'changed' });
  }

  // The cycle.

  private async cycle(run: number): Promise<boolean> {
    const engine = this.held();
    const live = () => {
      if (run !== this.run) throw new Stopped();
    };
    let state = this.state();
    if (!state.deviceId || !state.recording) {
      await this.introduce(state.deviceId);
      live();
      state = this.state();
    }
    let changed: boolean;
    if (state.needsSnapshot) {
      engine.call('sync.snapshot');
      changed = await this.pull(live);
      await this.push(live);
    } else {
      await this.push(live);
      changed = await this.pull(live);
    }
    const passed = await this.guarded(() =>
      engine.call<{ changed: boolean; timing: boolean }>('sync.passes', {
        timer: this.saved.timer ?? null,
      }),
    );
    this.timing = passed.timing;
    return changed || passed.changed;
  }

  /** Puts this browser on the account's list of devices. */
  private async introduce(known: string | null): Promise<void> {
    const engine = this.held();
    const deviceId = known ?? engine.call<string>('sync.newDeviceId');
    const body = engine.call<string>('sync.deviceBody', {
      deviceId,
      id: this.hosts.deviceName(),
      serverUrl: this.hosts.syncUrl,
    });
    await this.request('POST', 'v1/devices', body, undefined, deviceId);
    this.held().call('sync.pair', { id: deviceId, serverUrl: this.hosts.syncUrl });
  }

  private async push(live: () => void): Promise<void> {
    for (;;) {
      const batch = this.held().call<{ body: string; throughSeq: number; hlc: string } | null>(
        'sync.preparePush',
      );
      if (!batch) return;
      await this.request('POST', 'v1/push', batch.body);
      live();
      // Only now are these edits forgotten here: a push that was lost is
      // sent again, and the server takes the second as no change.
      this.held().call('sync.finishPush', { throughSeq: batch.throughSeq, hlc: batch.hlc });
    }
  }

  private async pull(live: () => void): Promise<boolean> {
    this.held().call('sync.beginPull');
    let since = this.state().cursor;
    for (;;) {
      const text = await this.request('GET', `v1/changes?since=${since}&limit=${PULL_PAGE}&wait=0`);
      live();
      const page = this.held().call<{ cursor: number; hasMore: boolean }>('sync.addPage', { text });
      since = page.cursor;
      if (!page.hasMore) break;
    }
    return this.held().call<{ changed: boolean }>('sync.applyPull').changed;
  }

  // The requests.

  private async token(): Promise<string> {
    const session = this.saved.session;
    if (!session) throw new Unauthorised();
    if (session.expiresAt - 60 > Date.now() / 1000) return session.accessToken;
    return (await this.refresh(session)).accessToken;
  }

  /** One refresh at a time: using a refresh token twice ends the session. */
  private refresh(session: Session): Promise<Session> {
    this.refreshing ??= (async () => {
      try {
        const next = await this.hosts.auth.refresh(session.refreshToken);
        if (this.saved.account !== session.userId) throw new Stopped();
        await this.keep({ ...this.saved, session: next, email: next.email ?? this.saved.email });
        return next;
      } catch (error) {
        if (error instanceof Refusal) throw new Unauthorised();
        throw error;
      }
    })().finally(() => {
      this.refreshing = null;
    });
    return this.refreshing;
  }

  private async request(
    method: string,
    path: string,
    body?: string,
    signal?: AbortSignal,
    device = this.state().deviceId,
  ): Promise<string> {
    const send = async (token: string): Promise<Response> => {
      const limit = AbortSignal.timeout(60_000);
      try {
        return await fetch(`${this.hosts.syncUrl}/${path}`, {
          method,
          body,
          signal: signal ? AbortSignal.any([signal, limit]) : limit,
          headers: {
            Authorization: `Bearer ${token}`,
            ...(device ? { 'X-Priority-Device': device } : {}),
            ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
          },
        });
      } catch {
        throw new Unreachable('Takt couldn’t be reached. Changes are kept here until it can.');
      }
    };
    let token = await this.token();
    let response = await send(token);
    if (response.status === 401) {
      const session = this.saved.session;
      if (!session) throw new Unauthorised();
      token =
        session.accessToken === token
          ? (await this.refresh(session)).accessToken
          : session.accessToken;
      response = await send(token);
    }
    if (response.status === 401) throw new Unauthorised();
    if (response.status === 402) throw new Unsubscribed();
    const text = await response.text().catch(() => {
      throw new Unreachable('The connection dropped. Changes are kept here until it’s back.');
    });
    if (!response.ok) {
      throw new Error(
        this.held().call<string>('sync.failure', { status: response.status, body: text }),
      );
    }
    return text;
  }
}
