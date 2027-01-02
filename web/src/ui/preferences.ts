// How this browser shows things. The device's own, so it stays here.

import { useEffect, useState } from 'preact/hooks';

const kept = new Map<string, unknown>();
const watchers = new Set<() => void>();

export function preference<T>(name: string, fallback: T): T {
  if (!kept.has(name)) {
    try {
      const text = localStorage.getItem(`takt.${name}`);
      if (text !== null) kept.set(name, JSON.parse(text));
    } catch {
      // Unreadable, so as if never set.
    }
  }
  return kept.has(name) ? (kept.get(name) as T) : fallback;
}

export function setPreference<T>(name: string, value: T): void {
  kept.set(name, value);
  try {
    localStorage.setItem(`takt.${name}`, JSON.stringify(value));
  } catch {
    // Kept until the tab closes.
  }
  watchers.forEach((watcher) => watcher());
}

// Changed in another tab.
addEventListener('storage', ({ key }) => {
  if (key !== null && !key.startsWith('takt.')) return;
  if (key === null) kept.clear();
  else kept.delete(key.slice('takt.'.length));
  watchers.forEach((watcher) => watcher());
});

/** A preference, drawn again wherever it is changed from. */
export function usePreference<T>(name: string, fallback: T): [T, (value: T) => void] {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
  return [preference(name, fallback), (value) => setPreference(name, value)];
}
