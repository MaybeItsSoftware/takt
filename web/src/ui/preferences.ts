// How this browser shows things. The device's own, so it stays here.

import { useState } from 'preact/hooks';

export function usePreference<T>(name: string, fallback: T): [T, (value: T) => void] {
  const key = `takt.${name}`;
  const [value, setValue] = useState<T>(() => {
    try {
      const kept = localStorage.getItem(key);
      return kept === null ? fallback : (JSON.parse(kept) as T);
    } catch {
      return fallback;
    }
  });
  return [
    value,
    (next) => {
      setValue(next);
      try {
        localStorage.setItem(key, JSON.stringify(next));
      } catch {
        // Kept until the tab closes.
      }
    },
  ];
}
