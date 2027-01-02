// Every key there is, and giving a command another. Kept in this browser, in
// the terms of the Mac's keymap file.

import { RotateCcw } from 'lucide-preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { say } from './actions';
import { COMMANDS } from './commands';
import { keysOf, keyText, spellings, useKeymap, type Bound, type Rebinding } from './keyboard';
import { IconButton } from './parts';
import { usePreference } from './preferences';

const SURFACES: Record<string, string> = {
  today: 'Today',
  board: 'the board',
  outline: 'an outline',
  matrix: 'the matrix',
};

/** All the keys that run it here, a surface's own after the rest. */
const every = (command: Bound) => [
  ...new Set([
    ...keysOf(command),
    ...Object.keys(command.surfaceKeys).flatMap((surface) => keysOf(command, surface)),
  ]),
];

export function KeysPage() {
  const keys = useKeymap();
  const [mine, setMine] = usePreference<Rebinding[]>('keymap', []);
  const [query, setQuery] = useState('');
  const [learning, setLearning] = useState<string | null>(null);
  if (!keys) return null;
  const wanted = query.trim().toLowerCase();
  const shown = keys.commands.filter(
    (command) =>
      command.id in COMMANDS &&
      (!wanted ||
        `${command.title} ${command.group}`.toLowerCase().includes(wanted) ||
        every(command).some((key) => key === wanted || keyText(key).toLowerCase() === wanted)),
  );
  const groups = [...new Set(shown.map((command) => command.group))];
  const context = (command: Bound) =>
    command.surface === 'anywhere' ? {} : { context: command.surface };
  /** What this browser has said about a command, taken back. */
  const without = (command: Bound) =>
    mine.filter(
      (one) =>
        one.command !== command.id &&
        !(one.command === null && command.shippedKeys.includes(one.key)),
    );
  const give = (command: Bound, key: string) => {
    setLearning(null);
    if (every(command).includes(key)) return;
    const had = keys.commands.find(
      (other) => other.id !== command.id && other.id in COMMANDS && keysOf(other).includes(key),
    );
    setMine([
      ...without(command).filter((one) => one.key !== key),
      ...command.shippedKeys
        .filter((old) => old !== key)
        .map((old) => ({ key: old, command: null, ...context(command) })),
      { key, command: command.id, ...context(command) },
    ]);
    say({ text: had ? `${keyText(key)} was for ${had.title}` : `${command.title}: ${keyText(key)}` });
  };
  return (
    <>
      <div class="keys-head">
        <input
          type="text"
          class="field"
          aria-label="Find a key or a command"
          placeholder="Find a key or a command"
          value={query}
          onInput={(event) => setQuery(event.currentTarget.value)}
        />
        {mine.length ? (
          <button type="button" class="button" onClick={() => setMine([])}>
            Use Takt’s keys
          </button>
        ) : null}
      </div>
      {keys.issues.map((issue) => (
        <p key={issue} class="problem">
          {issue}
        </p>
      ))}
      {shown.length === 0 ? <p class="empty">Nothing matches.</p> : null}
      {groups.map((group) => (
        <section key={group} class="settings-group">
          <h3>{group}</h3>
          {shown
            .filter((command) => command.group === group)
            .map((command) => (
              <div key={command.id} class="key-line" data-command={command.id}>
                <span>
                  {command.title}
                  {SURFACES[command.surface] ? (
                    <small class="quiet"> on {SURFACES[command.surface]}</small>
                  ) : null}
                </span>
                {learning === command.id ? (
                  <Learn
                    onKey={(key) => give(command, key)}
                    onLeave={() => setLearning(null)}
                  />
                ) : (
                  <>
                    <span class="key-caps">
                      {every(command).map((key) => (
                        <kbd key={key}>{keyText(key)}</kbd>
                      ))}
                    </span>
                    {command.changed ? (
                      <IconButton
                        icon={RotateCcw}
                        label={`Put back the keys for ${command.title}`}
                        onClick={() => setMine(without(command))}
                      />
                    ) : null}
                    {command.fixed ? null : (
                      <button
                        type="button"
                        class="button small"
                        aria-label={`Change the key for ${command.title}`}
                        onClick={() => setLearning(command.id)}
                      >
                        Change
                      </button>
                    )}
                  </>
                )}
              </div>
            ))}
        </section>
      ))}
    </>
  );
}

/** Takes the next key pressed. Escape and Tab leave it, as they do anywhere. */
function Learn(props: { onKey: (key: string) => void; onLeave: () => void }) {
  const box = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => box.current?.focus(), []);
  return (
    <button
      ref={box}
      type="button"
      class="button small learning"
      onBlur={props.onLeave}
      onKeyDown={(event) => {
        if (event.key === 'Tab') return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key === 'Escape') return props.onLeave();
        if (['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
        const key = spellings(event)[0];
        if (key) props.onKey(key);
      }}
    >
      Press a key
    </button>
  );
}
