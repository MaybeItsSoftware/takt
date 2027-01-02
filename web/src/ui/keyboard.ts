// The Mac's keys: a key press spelled as the core's catalogue spells it, and
// the command it runs on what is drawn. The bindings are the core's, with
// this browser's own keymap laid over them.

import { useEffect } from 'preact/hooks';
import { useView } from '../client';
import { canRun, here, run } from './commands';
import { preference, usePreference } from './preferences';
import type { Place } from './router';

export interface Bound {
  id: string;
  title: string;
  group: string;
  keys: string[];
  surfaceKeys: Record<string, string[]>;
  surface: string;
  motion: boolean;
  note: string | null;
  /** Reads which key ran it, so it can't be given another. */
  fixed: boolean;
  changed: boolean;
  shippedKeys: string[];
}

export interface Keys {
  commands: Bound[];
  unbound: Record<string, string[]>;
  issues: string[];
}

export const MAC = /Mac|iPhone|iPad/.test(navigator.platform);

/** One binding of this browser's, in a keymap file's terms. */
export interface Rebinding {
  key: string;
  /** Absent for a key taken away. */
  command: string | null;
  context?: string;
}

/** This browser's keys as the file the Mac reads (`keymap.json`). */
export function keymapText(mine: Rebinding[]): string {
  if (mine.length === 0) return '';
  return JSON.stringify(
    mine.map(({ key, command, context }) => ({
      ...(context && context !== 'anywhere' ? { context } : {}),
      bindings: { [key]: command },
    })),
    null,
    2,
  );
}

export function useKeymap(): Keys | null {
  const [mine] = usePreference<Rebinding[]>('keymap', []);
  return useView<Keys>('view.keymap', { text: keymapText(mine) }).data;
}

const inWindow = () => matchMedia('(display-mode: standalone)').matches;

const KEPT_ALWAYS = new Set([
  'tab', 'shift+tab', 'cmd+r', 'cmd+shift+r', 'cmd+option+i', 'cmd+option+j', 'cmd+shift+c',
]);
const KEPT_IN_A_TAB = new Set([
  'cmd+t', 'cmd+n', 'cmd+w', 'cmd+d', 'cmd+j', 'cmd+u', 'cmd+shift+t', 'cmd+shift+n',
  'cmd+shift+w', 'cmd+shift+a', 'cmd+shift+delete', 'cmd+tab', 'cmd+shift+tab',
  ...Array.from({ length: 10 }, (_, digit) => `cmd+${digit}`),
]);

/** A key Takt comes with that the browser needs for itself: another tab, a
 * reload, moving between the page's buttons. One the person binds is theirs. */
export function keptByBrowser(key: string): boolean {
  const told = MAC ? key.replace('ctrl+tab', 'cmd+tab') : key.replace('ctrl+', 'cmd+');
  return KEPT_ALWAYS.has(told) || (!inWindow() && KEPT_IN_A_TAB.has(told));
}

/** The keys a command answers to here. */
export function keysOf(command: Bound, surface?: string): string[] {
  const all = [
    ...(surface ? (command.surfaceKeys[surface] ?? []) : []),
    ...command.keys,
  ];
  return [...new Set(all)].filter(
    (key) => !keptByBrowser(key) || !command.shippedKeys.includes(key),
  );
}

const NAMED: Record<string, string> = {
  ' ': 'space',
  Enter: 'enter',
  Escape: 'escape',
  Backspace: 'delete',
  Delete: 'delete',
  ArrowUp: 'up',
  ArrowDown: 'down',
  ArrowLeft: 'left',
  ArrowRight: 'right',
  Home: 'home',
  End: 'end',
  PageUp: 'pageup',
  PageDown: 'pagedown',
  Tab: 'tab',
  F2: 'f2',
  ',': 'comma',
};

const CODES: Record<string, string> = {
  Minus: '-',
  Equal: '=',
  Comma: 'comma',
  Period: '.',
  Slash: '/',
  Semicolon: ';',
  BracketLeft: '[',
  BracketRight: ']',
};

/** Every way the catalogue might spell a key press, likeliest first: on a
 * computer without a Command key, Control is it, and then itself. */
export function spellings(event: KeyboardEvent): string[] {
  const bases: string[] = [];
  const typed = NAMED[event.key] ?? (event.key.length === 1 ? event.key.toLowerCase() : null);
  if (typed) bases.push(typed);
  const held = event.metaKey || event.ctrlKey || event.altKey;
  if (held && !NAMED[event.key]) {
    // Option and Shift change what a key types, so read the key itself too.
    const plain = /^(?:Key|Digit)(.)$/.exec(event.code)?.[1].toLowerCase() ?? CODES[event.code];
    if (plain && !bases.includes(plain)) {
      if (event.altKey) bases.unshift(plain);
      else bases.push(plain);
    }
  }
  const commands = MAC
    ? [[event.metaKey && 'cmd', event.ctrlKey && 'ctrl']]
    : event.ctrlKey
      ? [['cmd'], ['ctrl']]
      : [[]];
  if (!MAC && event.metaKey) return [];
  return commands.flatMap((command) =>
    bases.map((base) => {
      const letter = base.length > 1 || /\p{L}/u.test(base);
      // A character typed with Shift is the character: `?`, not Shift and /.
      const shift = event.shiftKey && (letter || held);
      return [...command, event.altKey && 'option', shift && 'shift', base]
        .filter(Boolean)
        .join('+');
    }),
  );
}

const GLYPHS: Record<string, string> = MAC
  ? { cmd: '⌘', ctrl: '⌃', option: '⌥', shift: '⇧' }
  : { cmd: 'Ctrl', ctrl: 'Ctrl', option: 'Alt', shift: 'Shift' };
const NAMES: Record<string, string> = {
  comma: ',',
  up: '↑',
  down: '↓',
  left: '←',
  right: '→',
  enter: MAC ? '↩' : 'Enter',
  delete: MAC ? '⌫' : 'Delete',
  escape: 'Esc',
  space: 'Space',
  tab: 'Tab',
  home: 'Home',
  end: 'End',
  pageup: 'Page Up',
  pagedown: 'Page Down',
};

/** A key as it is printed: `⇧⌘K`, `Ctrl+Shift+K`, `g g`. */
export function keyText(key: string): string {
  if (/^[a-z]{2}$/.test(key) && !NAMES[key]) return `${key[0]} ${key[1]}`;
  const parts = key === '+' ? ['+'] : key.split('+');
  const base = parts.pop() || '+';
  const printed = NAMES[base] ?? (parts.length && base.length === 1 ? base.toUpperCase() : base);
  const held = parts.map((part) => GLYPHS[part] ?? part);
  const order = ['⌃', '⌥', '⇧', '⌘'];
  if (MAC) held.sort((a, b) => order.indexOf(a) - order.indexOf(b));
  return [...held, printed].join(MAC ? '' : '+');
}

export function surfaceOf(place: Place): string {
  if (place.at === 'today') return 'today';
  return place.at === 'scope' ? place.view : 'anywhere';
}

/** What a key does on a surface: the surface's own, else the one it has
 * everywhere, unless it was taken away there. */
function commandFor(keys: Keys, surface: string, key: string): Bound | undefined {
  const answers = (command: Bound) => keysOf(command, surface).includes(key);
  return (
    keys.commands.find(
      (command) =>
        (command.surface === surface && answers(command)) ||
        command.surfaceKeys[surface]?.includes(key),
    ) ??
    (keys.unbound[surface]?.includes(key)
      ? undefined
      : keys.commands.find(
          (command) => command.surface === 'anywhere' && keysOf(command).includes(key),
        ))
  );
}

/** The ones that work from inside a field, where other keys type. */
const WHILE_TYPING = new Set(['goCommandPalette', 'focusFinish', 'focusStop', 'windowSyncNow']);

const WAIT = 1000;

/** Listens for as long as the workspace is drawn. */
export function useKeyboard(): void {
  const keys = useKeymap();
  useEffect(() => {
    if (!keys) return;
    let begun = '';
    let timer: ReturnType<typeof setTimeout> | undefined;
    const forget = () => {
      clearTimeout(timer);
      begun = '';
    };
    /** Whether a longer key starts with this one here. */
    const opens = (surface: string, first: string) =>
      keys.commands.some(
        (command) =>
          (command.surface === 'anywhere' || command.surface === surface) &&
          canRun(command.id, here()) &&
          keysOf(command, surface).some(
            (key) => key.length === 2 && key !== 'up' && key !== 'f2' && key[0] === first,
          ),
      );
    const pressed = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const target = event.target as HTMLElement;
      if (target.closest?.('dialog, [role="dialog"]')) return;
      const typing = Boolean(target.closest?.('input, textarea, [contenteditable="true"]'));
      const at = here();
      const surface = surfaceOf(at.place);
      const pressedKeys = spellings(event);
      if (pressedKeys.length === 0) return;
      const plain = pressedKeys[0];
      // Enter and Space press the button that has the keyboard. A row that is
      // open already has nothing left to press, so there they are Takt's.
      if (plain === 'enter' || plain === 'space') {
        const button = target.closest?.('button, a, summary');
        const row = button?.matches('.row-open') ? button.closest<HTMLElement>('[data-task]') : null;
        if (button && (!row || row.dataset.task !== at.task)) return;
      }
      const go = (key: string) => {
        const command = commandFor(keys, surface, key);
        if (!command || (typing && !WHILE_TYPING.has(command.id))) return false;
        if (!canRun(command.id, at)) return false;
        event.preventDefault();
        void run(command.id, key);
        return true;
      };
      if (!typing && plain.length === 1) {
        const both = begun + plain;
        const waiting = begun !== '';
        forget();
        if (waiting && go(both)) return;
        if (opens(surface, plain)) {
          event.preventDefault();
          begun = plain;
          // One that is also a key of its own runs once nothing follows it.
          timer = setTimeout(() => {
            begun = '';
            go(plain);
          }, WAIT);
          return;
        }
      } else {
        forget();
      }
      for (const key of pressedKeys) if (go(key)) return;
    };
    addEventListener('keydown', pressed);
    return () => {
      forget();
      removeEventListener('keydown', pressed);
    };
  }, [keys]);
}

/** The keymap as it is kept, for reads outside a component. */
export const keptKeymap = () => keymapText(preference<Rebinding[]>('keymap', []));

/** Whether there is likely a keyboard to show keys for. */
export const usesKeys = () => matchMedia('(any-hover: hover)').matches;
