// Notifications from the browser, for anything that has to reach someone
// looking elsewhere: reminders here, the end of a focus block from Focus.
// They show only while Takt is open in some tab.

import { useEffect, useState } from 'preact/hooks';

export type Permission =
  | 'granted'
  | 'denied'
  /** Not asked yet. */
  | 'default'
  /** This browser has none: an iPhone's, unless Takt is on its home screen. */
  | 'unsupported';

const watchers = new Set<() => void>();

export function permission(): Permission {
  return 'Notification' in globalThis ? Notification.permission : 'unsupported';
}

/** Asks the person. Only ever from a button they pressed: browsers ignore
 * it otherwise, and some then never ask again. */
export async function askPermission(): Promise<Permission> {
  if (permission() === 'default') await Notification.requestPermission();
  watchers.forEach((watcher) => watcher());
  return permission();
}

/** The permission, drawn again when it changes, in the browser's own settings too. */
export function usePermission(): Permission {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    let status: PermissionStatus | undefined;
    let here = true;
    navigator.permissions?.query({ name: 'notifications' }).then(
      (found) => {
        if (!here) return;
        status = found;
        found.addEventListener('change', watcher);
      },
      () => undefined,
    );
    return () => {
      here = false;
      watchers.delete(watcher);
      status?.removeEventListener('change', watcher);
    };
  }, []);
  return permission();
}

const SHOWN = 'takt.notified';
const KEEP_MS = 2 * 24 * 60 * 60 * 1000;

/** Whether this tab is the one to show `id`: every open tab keeps the same
 * clock, and only the first to ask gets yes. */
async function claim(id: string): Promise<boolean> {
  const take = () => {
    try {
      const now = Date.now();
      const shown = JSON.parse(localStorage.getItem(SHOWN) ?? '{}') as Record<string, number>;
      if (id in shown) return false;
      const kept = Object.entries(shown).filter(([, at]) => now - at < KEEP_MS);
      localStorage.setItem(SHOWN, JSON.stringify({ ...Object.fromEntries(kept), [id]: now }));
    } catch {
      // No storage to share, so no other tab to share it with.
    }
    return true;
  };
  return navigator.locks ? navigator.locks.request(SHOWN, async () => take()) : take();
}

/** Shows a notification, once however many tabs ask for the same `id`.
 * Answers whether this call showed it. */
export async function notify(what: {
  /** Names this one event (`focus.<block>.end`), and replaces an earlier
   * notification of the same id. */
  id: string;
  title: string;
  body?: string;
  /** Run on a press, after this tab is brought to the front. */
  onOpen?: () => void;
}): Promise<boolean> {
  if (permission() !== 'granted' || !(await claim(what.id))) return false;
  const options = { body: what.body, tag: what.id, icon: '/icon-512.png' };
  try {
    const shown = new Notification(what.title, options);
    shown.onclick = () => {
      window.focus();
      shown.close();
      what.onOpen?.();
    };
    return true;
  } catch {
    // Chrome on Android shows them only through a service worker.
    const worker = await navigator.serviceWorker?.getRegistration();
    await worker?.showNotification(what.title, options);
    return worker !== undefined;
  }
}
