// Waits for a time. A page in the background has its own timers slowed to
// one a minute; a worker's are not.

const waiting = new Map<string, ReturnType<typeof setTimeout>>();

addEventListener('message', ({ data }: MessageEvent<{ id: string; at: number | null }>) => {
  clearTimeout(waiting.get(data.id));
  waiting.delete(data.id);
  if (data.at === null) return;
  const wait = (): void => {
    const left = data.at! - Date.now();
    if (left <= 0) {
      waiting.delete(data.id);
      postMessage(data.id);
    } else {
      // setTimeout counts in 32 bits; a longer wait is taken in turns.
      waiting.set(data.id, setTimeout(wait, Math.min(left, 2 ** 30)));
    }
  };
  wait();
});
