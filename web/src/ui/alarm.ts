import { useEffect, useRef } from 'preact/hooks';

let worker: Worker | null = null;
let lastId = 0;
const rings = new Map<string, () => void>();

function clock(): Worker {
  if (!worker) {
    worker = new Worker(new URL('../worker/alarm.ts', import.meta.url), { type: 'module' });
    worker.onmessage = ({ data }: MessageEvent<string>) => {
      const ring = rings.get(data);
      rings.delete(data);
      ring?.();
    };
  }
  return worker;
}

/** Runs `ring` at a time, on time in a tab that isn't being looked at too.
 * Nothing while `at` is null; changed or left before then, it doesn't ring. */
export function useAlarm(at: number | null, ring: () => void): void {
  const latest = useRef(ring);
  latest.current = ring;
  useEffect(() => {
    if (at === null) return;
    lastId += 1;
    const id = String(lastId);
    rings.set(id, () => latest.current());
    clock().postMessage({ id, at });
    return () => {
      rings.delete(id);
      clock().postMessage({ id, at: null });
    };
  }, [at]);
}
