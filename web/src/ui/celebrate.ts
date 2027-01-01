// What a row does as its task is finished, and the quiet sound with it, by
// the names the apps use (desktop/src/state/celebration.rs). Drawn over the
// row rather than in it: the row may move or go while it plays.

import { preference } from './preferences';

export type Celebration = 'strike' | 'spark' | 'fold' | 'none';

export const CELEBRATIONS: { value: Celebration; label: string }[] = [
  { value: 'strike', label: 'Strike' },
  { value: 'spark', label: 'Spark' },
  { value: 'fold', label: 'Fold' },
  { value: 'none', label: 'None' },
];

export function celebrate(id: string): void {
  if (preference('celebrationSound', false)) chime();
  const row = document.querySelector<HTMLElement>(`.content [data-task="${CSS.escape(id)}"]`);
  if (row) play(row);
}

/** Plays the chosen effect over an element. */
export function play(row: HTMLElement): void {
  const style = preference<Celebration>('celebration', 'strike');
  if (style === 'none' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const at = row.getBoundingClientRect();
  const over = document.createElement('div');
  over.className = 'celebration';
  Object.assign(over.style, {
    left: `${at.left}px`,
    top: `${at.top}px`,
    width: `${at.width}px`,
    height: `${at.height}px`,
  });
  over.setAttribute('aria-hidden', 'true');
  document.body.append(over);
  const part = (name: string) => {
    const element = document.createElement('div');
    element.className = name;
    over.append(element);
    return element;
  };
  const playing: Animation[] = [];
  if (style === 'strike') {
    playing.push(
      part('celebration-tint').animate([{ opacity: 0.25 }, { opacity: 0 }], 600),
      part('celebration-line').animate(
        [
          { transform: 'scaleX(0)', opacity: 1 },
          { transform: 'scaleX(1)', opacity: 1, offset: 0.6 },
          { transform: 'scaleX(1)', opacity: 0 },
        ],
        { duration: 600, easing: 'ease-out' },
      ),
    );
  } else if (style === 'fold') {
    playing.push(
      part('celebration-tint').animate(
        [
          { transform: 'scaleY(1)', opacity: 0.55 },
          { transform: 'scaleY(0)', opacity: 0.55 },
        ],
        { duration: 450, easing: 'ease-in' },
      ),
    );
  } else {
    for (let index = 0; index < 18; index += 1) {
      const spark = part(index % 3 === 0 ? 'celebration-spark accent' : 'celebration-spark');
      spark.style.left = `${4 + Math.random() * 92}%`;
      const across = (Math.random() - 0.5) * 60;
      const up = -10 - Math.random() * 30;
      playing.push(
        spark.animate(
          [
            { transform: 'translate(0, 0)', opacity: 1 },
            { transform: `translate(${across}px, ${up}px)`, opacity: 0 },
          ],
          { duration: 500 + Math.random() * 300, easing: 'ease-out' },
        ),
      );
    }
  }
  void Promise.allSettled(playing.map((one) => one.finished)).then(() => over.remove());
}

let audio: AudioContext | undefined;

/** Two soft notes. */
export function chime(): void {
  try {
    audio ??= new AudioContext();
    void audio.resume();
    const start = audio.currentTime;
    [659.25, 987.77].forEach((pitch, index) => {
      const note = audio!.createOscillator();
      const level = audio!.createGain();
      const at = start + index * 0.09;
      note.frequency.value = pitch;
      level.gain.setValueAtTime(0, at);
      level.gain.linearRampToValueAtTime(0.06, at + 0.01);
      level.gain.exponentialRampToValueAtTime(0.0001, at + 0.35);
      note.connect(level).connect(audio!.destination);
      note.start(at);
      note.stop(at + 0.4);
    });
  } catch {
    // No sound here; the tick is still there to see.
  }
}
