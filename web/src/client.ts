// The page's side of the worker: calls, news, and reads that stay current.

import { useEffect, useRef, useState } from 'preact/hooks';
import { server } from './server';
import { OPENING, Refusal, type News, type Reply, type Status } from './shared';

const worker = new Worker(new URL('./worker/index.ts', import.meta.url), {
  type: 'module',
  // A worker can't read localStorage, so it is told by its name.
  name: JSON.stringify(server()),
});

let lastId = 0;
const answers = new Map<number, { resolve(value: never): void; reject(error: Error): void }>();

let status: Status = OPENING;
let outdated = false;
/** Counts changes to the workspace; a view drawn from an older one is read again. */
let version = 0;
const watchers = new Set<() => void>();
const changed = () => watchers.forEach((watcher) => watcher());

worker.onmessage = ({ data }: MessageEvent<Reply | News>) => {
  if ('news' in data) {
    if (data.news === 'status') status = data.status;
    else if (data.news === 'changed') version += 1;
    else outdated = true;
    changed();
    return;
  }
  const answer = answers.get(data.id);
  answers.delete(data.id);
  if (data.error) answer?.reject(new Refusal(data.error.code, data.error.message));
  else answer?.resolve(data.ok as never);
};

worker.onerror = (event) => {
  console.error('takt: the worker failed', event.message);
  status = { ...status, phase: 'failed', problem: 'Takt couldn’t start in this browser.' };
  changed();
};

export function call<T = unknown>(method: string, args: unknown = null): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    lastId += 1;
    answers.set(lastId, { resolve: resolve as (value: never) => void, reject });
    worker.postMessage({ id: lastId, method, args });
  });
}

/** Draws again when the status or the workspace changes. */
function useNews(): void {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
}

export function useStatus(): { status: Status; outdated: boolean } {
  useNews();
  return { status, outdated };
}

export interface View<T> {
  data: T | null;
  error: Refusal | null;
  /** Answered, so nothing in `data` means there is nothing. */
  loaded: boolean;
}

/** A read of the workspace, asked again whenever it changes. The last answer
 * stays drawn meanwhile, unless it was for something else. */
export function useView<T>(method: string, args: unknown = null, tick = 0): View<T> {
  useNews();
  const key = `${method} ${JSON.stringify(args)}`;
  const [answer, setAnswer] = useState<View<T> & { key: string }>({
    key,
    data: null,
    error: null,
    loaded: false,
  });
  const asked = useRef(0);
  const ready = status.ready;
  const at = version;
  useEffect(() => {
    if (!ready) return;
    asked.current += 1;
    const mine = asked.current;
    call<T>(method, args).then(
      (data) => mine === asked.current && setAnswer({ key, data, error: null, loaded: true }),
      (error: Refusal) => mine === asked.current && setAnswer({ key, data: null, error, loaded: true }),
    );
  }, [key, ready, at, tick]);
  return answer.key === key ? answer : { data: null, error: null, loaded: false };
}

export function start(): void {
  const inFront = () => void call('inFront', document.visibilityState === 'visible');
  document.addEventListener('visibilitychange', inFront);
  inFront();
  call<Status>('status').then((now) => {
    status = now;
    changed();
  }, console.error);
  addEventListener('beforeunload', (event) => {
    // Kept in the browser's storage they will be sent next time; without
    // any, closing now loses them.
    if (status.unsent && !status.lasting) event.preventDefault();
  });
  // Asks the browser not to clear the workspace when it is short of room.
  void navigator.storage?.persist?.();
}
