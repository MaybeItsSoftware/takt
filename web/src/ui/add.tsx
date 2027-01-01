// The line new tasks are typed on. The core reads the words after the title
// ("45m #work @fri !1"), and what it read is shown while typing.

import { Plus } from 'lucide-preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { call } from '../client';
import { edit } from './actions';

interface Read {
  title: string;
  labels: string[];
  problem: string | null;
}

export function AddTask(props: {
  /** What the task is added with, besides its text. */
  into: Record<string, unknown>;
  placeholder?: string;
  label?: string;
  /** Takes the keyboard for `n`. */
  main?: boolean;
  onLeave?: () => void;
}) {
  const [text, setText] = useState('');
  const [read, setRead] = useState<Read | null>(null);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (props.onLeave) input.current?.focus();
  }, []);
  useEffect(() => {
    if (!text.trim()) return setRead(null);
    let current = true;
    call<Read>('view.capture', { text }).then(
      (answer) => current && setRead(answer),
      () => undefined,
    );
    return () => void (current = false);
  }, [text]);
  const hint = read?.problem ?? (read?.labels.length ? read.labels.join(', ') : null);
  const add = async () => {
    const typed = text.trim();
    if (!typed) return props.onLeave?.();
    // Cleared first, so the next one can be typed straight away.
    setText('');
    if ((await edit('task.add', { ...props.into, text: typed })) === undefined) {
      setText((now) => now || typed);
    }
  };
  return (
    <form
      class="add"
      onSubmit={(event) => {
        event.preventDefault();
        void add();
      }}
    >
      <Plus size={16} aria-hidden="true" />
      <input
        ref={input}
        type="text"
        enterkeyhint="done"
        data-add={props.main ? true : undefined}
        aria-label={props.label ?? 'Add a task'}
        placeholder={props.placeholder ?? 'Add a task'}
        value={text}
        onInput={(event) => setText(event.currentTarget.value)}
        onBlur={() => !text.trim() && props.onLeave?.()}
        onKeyDown={(event) => {
          if (event.key !== 'Escape') return;
          event.stopPropagation();
          setText('');
          event.currentTarget.blur();
        }}
      />
      {hint ? (
        <span class={read?.problem ? 'add-hint problem' : 'add-hint'} aria-live="polite">
          {hint}
        </span>
      ) : null}
      {text.trim() ? (
        <button type="submit" class="button small primary">
          Add
        </button>
      ) : null}
    </form>
  );
}
