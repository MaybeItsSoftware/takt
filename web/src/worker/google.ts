// Google Calendar, as desktop/src/google/calendar.rs keeps it: the core says
// what to ask, merges what came back and says what to write; this sends it.
// A page gets Google's leave (src/google.ts), which lasts an hour.

import { Refusal } from '../shared';

export interface Grant {
  accessToken: string;
  /** Milliseconds since the epoch. */
  expiresAt: number;
}

interface Request {
  method: string;
  url: string;
  headers: Record<string, string>;
  body: string | null;
}

interface Push {
  request: Request;
  onConflict: Request | null;
  [field: string]: unknown;
}

interface Settings {
  calendarId: string | null;
  agendaCalendarIds: string[];
}

export interface CalendarState {
  /** Whether Google's leave still stands. */
  connected: boolean;
  /** Something is chosen that needs it. */
  wanted: boolean;
  lastAtMs: number | null;
  problem: string | null;
}

interface Hosts {
  engine<T>(method: string, args?: unknown): T;
  grant(): Grant | null;
  forget(): Promise<void>;
}

const PASS_EVERY = 5 * 60_000;
/** After an edit here, so a run of them is one pass. */
const PASS_AFTER_EDIT = 20_000;
const AGENDA_EVERY = 5 * 60_000;
const MINUTE = 60_000;

interface Page {
  calendarId: string;
  body: string;
}

export class Calendars {
  private lastAtMs: number | null = null;
  private triedAt = 0;
  private problem: string | null = null;
  private working = false;
  private editedAt = 0;
  private day: { key: string; at: number; pages: Page[] } | null = null;

  constructor(private readonly hosts: Hosts) {}

  private get token(): string | null {
    const grant = this.hosts.grant();
    return grant && grant.expiresAt - MINUTE > Date.now() ? grant.accessToken : null;
  }

  state(): CalendarState {
    const settings = this.hosts.engine<Settings>('view.calendarSettings');
    return {
      connected: this.token !== null,
      wanted: settings.calendarId !== null || settings.agendaCalendarIds.length > 0,
      lastAtMs: this.lastAtMs,
      problem: this.problem,
    };
  }

  edited(): void {
    this.editedAt = Date.now();
  }

  /** What changed elsewhere isn't known until it is asked for again. */
  stale(): void {
    this.triedAt = 0;
    this.day = null;
    this.problem = null;
  }

  private async send(request: Request): Promise<{ status: number; body: string }> {
    let answer: Response;
    try {
      answer = await fetch(request.url, {
        method: request.method,
        headers: request.headers,
        body: request.body ?? undefined,
        signal: AbortSignal.timeout(30_000),
      });
    } catch {
      throw new Refusal('offline', 'Google couldn’t be reached.');
    }
    return { status: answer.status, body: await answer.text() };
  }

  private async refused(status: number, body: string): Promise<Refusal> {
    if (status === 401) {
      await this.hosts.forget();
      return new Refusal('google', 'Connect Google again to carry on.');
    }
    let said: string | undefined;
    try {
      said = (JSON.parse(body) as { error?: { message?: string } }).error?.message;
    } catch {
      // Not one of Google's own answers.
    }
    return new Refusal('google', said ?? `Google Calendar answered ${status}.`);
  }

  private needToken(): string {
    const token = this.token;
    if (!token) throw new Refusal('google', 'Connect Google again to carry on.');
    return token;
  }

  /** Every calendar the account has, for choosing among. */
  async list(): Promise<unknown[]> {
    const token = this.needToken();
    const all: unknown[] = [];
    let pageToken: string | null = null;
    do {
      const { status, body } = await this.send(
        this.hosts.engine('calendar.request', { read: 'calendars', token, pageToken }),
      );
      if (status !== 200) throw await this.refused(status, body);
      const read = this.hosts.engine<{ calendars: unknown[]; page: string | null }>(
        'calendar.calendars',
        { body },
      );
      all.push(...read.calendars);
      pageToken = read.page;
    } while (pageToken);
    return all;
  }

  /** Runs a pass if one is due. Answers whether a task here may have changed. */
  async pass(): Promise<boolean> {
    const token = this.token;
    if (!token || this.working) return false;
    const now = Date.now();
    const due =
      now - this.triedAt > PASS_EVERY ||
      (this.editedAt > this.triedAt && now - this.editedAt > PASS_AFTER_EDIT);
    if (!due) return false;
    this.working = true;
    this.triedAt = now;
    try {
      const changed = await this.run(token);
      this.problem = null;
      return changed;
    } catch (error) {
      this.problem = (error as Error).message;
      return false;
    } finally {
      this.working = false;
    }
  }

  private async run(token: string): Promise<boolean> {
    const pass = this.hosts.engine<{ calendarId: string; syncToken: string | null } | null>(
      'calendar.begin',
    );
    if (!pass) return false;
    const { calendarId } = pass;
    let { syncToken } = pass;
    let pages: string[] = [];
    let pageToken: string | null = null;
    let next: string | null = null;
    for (;;) {
      const { status, body } = await this.send(
        this.hosts.engine('calendar.request', {
          read: 'changes',
          calendarId,
          syncToken,
          pageToken,
          token,
        }),
      );
      if (status === 410 && syncToken) {
        // The feed forgot this browser: read it whole.
        this.hosts.engine('calendar.feed', { calendarId, syncToken: null });
        [syncToken, pageToken, pages] = [null, null, []];
        continue;
      }
      if (status !== 200) throw await this.refused(status, body);
      pages.push(body);
      const read = this.hosts.engine<{ page: string | null; sync: string | null }>(
        'calendar.next',
        { calendarId, body },
      );
      pageToken = read.page;
      if (!pageToken) {
        next = read.sync;
        break;
      }
    }
    const merged = this.hosts.engine<{ updated: number; imported: number; pushes: Push[] }>(
      'calendar.reconcile',
      { calendarId, pages, full: syncToken === null, token },
    );
    const failures: string[] = [];
    for (const { request, onConflict, ...push } of merged.pushes) {
      let answer = await this.send(request);
      if (answer.status === 409 && onConflict) answer = await this.send(onConflict);
      const filed = this.hosts.engine<{ outcome: string; detail?: string }>('calendar.pushed', {
        ...push,
        ...answer,
      });
      if (filed.outcome === 'unauthorized') throw await this.refused(401, '');
      if (filed.outcome === 'failed') failures.push(filed.detail ?? 'Google refused a change.');
    }
    this.hosts.engine('calendar.feed', { calendarId, syncToken: next });
    this.lastAtMs = Date.now();
    if (failures.length) throw new Refusal('google', failures[0]);
    return merged.updated + merged.imported > 0;
  }

  /** A day's events from the calendars Today shows. */
  async agenda(fromMs: number, toMs: number): Promise<unknown[]> {
    const { agendaCalendarIds: ids } = this.hosts.engine<Settings>('view.calendarSettings');
    const token = this.token;
    const key = JSON.stringify([fromMs, toMs, ids]);
    const kept = this.day?.key === key ? this.day : null;
    if (ids.length && token && (!kept || Date.now() - kept.at > AGENDA_EVERY)) {
      try {
        this.day = { key, at: Date.now(), pages: await this.window(ids, fromMs, toMs, token) };
      } catch (error) {
        this.problem = (error as Error).message;
        // What was read before is better than an empty day.
        if (kept) kept.at = Date.now();
      }
    }
    const pages = this.day?.key === key ? this.day.pages : [];
    return pages.length ? this.hosts.engine('calendar.agenda', { fromMs, toMs, pages }) : [];
  }

  private async window(ids: string[], fromMs: number, toMs: number, token: string) {
    const pages: Page[] = [];
    for (const calendarId of ids) {
      let pageToken: string | null = null;
      do {
        const { status, body } = await this.send(
          this.hosts.engine('calendar.request', {
            read: 'window',
            calendarId,
            fromMs,
            toMs,
            pageToken,
            token,
          }),
        );
        // One that is gone, or no longer shared, leaves the others.
        if (status === 404 || status === 403) break;
        if (status !== 200) throw await this.refused(status, body);
        pages.push({ calendarId, body });
        pageToken = this.hosts.engine<{ page: string | null }>('calendar.next', {
          calendarId,
          body,
        }).page;
      } while (pageToken);
    }
    return pages;
  }
}
