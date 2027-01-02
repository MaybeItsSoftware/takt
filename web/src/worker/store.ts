// The sign-in, kept between visits. IndexedDB because a worker has no
// localStorage, and because only the tab holding the workspace may refresh
// the session: GoTrue ends a session whose refresh token is used twice.

import type { Session } from './auth';
import type { Grant } from './google';

export interface Saved {
  session: Session | null;
  /** Kept when a session ends by itself, to offer the address again. */
  email: string | null;
  account: string | null;
  /** The focus session started in this browser, whose time it banks. */
  timer?: string | null;
  /** Google's leave to use its calendars, for the hour it lasts. */
  google?: Grant | null;
}

const NOBODY: Saved = { session: null, email: null, account: null };

export interface Store {
  load(): Promise<Saved>;
  save(saved: Saved): Promise<void>;
}

function asked<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export class BrowserStore implements Store {
  private database: Promise<IDBDatabase> | null = null;
  /** Used alone where IndexedDB is refused: signed in until the tab closes. */
  private held: Saved = NOBODY;

  private open(): Promise<IDBDatabase> {
    this.database ??= new Promise((resolve, reject) => {
      const request = indexedDB.open('takt', 1);
      request.onupgradeneeded = () => request.result.createObjectStore('signIn');
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    return this.database;
  }

  async load(): Promise<Saved> {
    try {
      const store = (await this.open()).transaction('signIn').objectStore('signIn');
      return ((await asked(store.get('saved'))) as Saved | undefined) ?? NOBODY;
    } catch {
      return this.held;
    }
  }

  async save(saved: Saved): Promise<void> {
    this.held = saved;
    try {
      const store = (await this.open()).transaction('signIn', 'readwrite').objectStore('signIn');
      await asked(store.put(saved, 'saved'));
    } catch (error) {
      console.warn('takt: the sign-in couldn’t be kept', error);
    }
  }
}
