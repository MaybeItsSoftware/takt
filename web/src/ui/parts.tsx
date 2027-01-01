// The controls every screen is made of.

import { Check as CheckIcon, ChevronDown, ChevronLeft, ChevronRight, Search, X } from 'lucide-preact';
import type { ComponentChildren, RefObject } from 'preact';
import { createPortal } from 'preact/compat';
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { daysAway, toDay } from '../format';

type Icon = typeof CheckIcon;

export function usePhone(): boolean {
  const query = useMemo(() => matchMedia('(max-width: 760px)'), []);
  const [phone, setPhone] = useState(query.matches);
  useEffect(() => {
    const changed = () => setPhone(query.matches);
    query.addEventListener('change', changed);
    return () => query.removeEventListener('change', changed);
  }, [query]);
  return phone;
}

export function IconButton(props: {
  icon: Icon;
  label: string;
  onClick: (event: MouseEvent) => void;
  disabled?: boolean;
  pressed?: boolean;
  expanded?: boolean;
  class?: string;
}) {
  const { icon: Drawn } = props;
  return (
    <button
      type="button"
      class={`icon-button ${props.class ?? ''}`}
      aria-label={props.label}
      title={props.label}
      disabled={props.disabled}
      aria-pressed={props.pressed}
      aria-expanded={props.expanded}
      onClick={props.onClick}
    >
      <Drawn size={16} aria-hidden="true" />
    </button>
  );
}

export function Tick(props: {
  done: boolean;
  cancelled?: boolean;
  label: string;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={props.done}
      aria-label={props.label}
      class="tick"
      onClick={(event) => {
        event.stopPropagation();
        props.onToggle();
      }}
    >
      <span class="tick-box">
        {props.cancelled ? <X size={12} /> : props.done ? <CheckIcon size={12} /> : null}
      </span>
    </button>
  );
}

export function Switch(props: { label: string; on: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={props.on}
      class="switch-row"
      onClick={() => props.onChange(!props.on)}
    >
      <span>{props.label}</span>
      <span class="switch" aria-hidden="true" />
    </button>
  );
}

export function Segments<T extends string>(props: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div class="segments" role="group" aria-label={props.label}>
      {props.options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === props.value}
          onClick={() => option.value !== props.value && props.onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

const FOCUSABLE = 'button:not(:disabled), input, textarea, [tabindex="0"]';

/** A panel under what opened it; a sheet from the bottom on a phone. */
export function Popover(props: {
  anchor: HTMLElement;
  label: string;
  onClose: () => void;
  children: ComponentChildren;
  /** As wide as what opened it, at least. */
  fit?: boolean;
}) {
  const phone = usePhone();
  const panel = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    const element = panel.current;
    if (!element) return;
    if (!phone) {
      const from = props.anchor.getBoundingClientRect();
      const size = element.getBoundingClientRect();
      const below = from.bottom + 4;
      const top =
        below + size.height <= innerHeight - 8
          ? below
          : Math.max(8, Math.min(from.top - 4 - size.height, innerHeight - 8 - size.height));
      const left = Math.max(8, Math.min(from.left, innerWidth - 8 - size.width));
      setPlace({ left, top });
    }
    (
      element.querySelector<HTMLElement>('[data-first]') ??
      element.querySelector<HTMLElement>(FOCUSABLE)
    )?.focus();
  }, [phone]);

  const close = () => {
    props.onClose();
    props.anchor.focus();
  };

  return createPortal(
    <div class={phone ? 'layer sheet-layer' : 'layer'} onClick={close}>
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label={props.label}
        class={phone ? 'sheet' : 'popover'}
        style={
          phone
            ? undefined
            : {
                left: place?.left ?? 0,
                top: place?.top ?? 0,
                visibility: place ? 'visible' : 'hidden',
                minWidth: props.fit ? props.anchor.offsetWidth : undefined,
              }
        }
        onClick={(event) => event.stopPropagation()}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.key === 'Escape') {
            event.preventDefault();
            close();
          }
          if (event.key === 'Tab') keepInside(event, panel);
        }}
      >
        {props.children}
      </div>
    </div>,
    // Anything outside an open dialog is beneath it and can't be pressed.
    props.anchor.closest('dialog') ?? document.body,
  );
}

export function keepInside(event: KeyboardEvent, panel: RefObject<HTMLElement | null>): void {
  const inside = [...(panel.current?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])];
  if (inside.length === 0) return;
  const [first, last] = [inside[0], inside[inside.length - 1]];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

/** Arrow keys among the choices of a menu or a list of options. */
function walk(event: KeyboardEvent, within: HTMLElement | null): void {
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  if (!step || !within) return;
  event.preventDefault();
  const choices = [...within.querySelectorAll<HTMLElement>('[data-choice]')];
  const at = choices.indexOf(document.activeElement as HTMLElement);
  choices[(at + step + choices.length) % choices.length]?.focus();
}

export interface MenuItem {
  label: string;
  icon?: Icon;
  danger?: boolean;
  /** Draws a line above, starting a new group. */
  apart?: boolean;
  /** Given what opened the menu, for a panel that opens in its place. */
  onPick: (anchor: HTMLElement) => void;
}

export function Menu(props: {
  anchor: HTMLElement;
  label: string;
  items: MenuItem[];
  onClose: () => void;
}) {
  const list = useRef<HTMLDivElement>(null);
  return (
    <Popover anchor={props.anchor} label={props.label} onClose={props.onClose}>
      <div ref={list} role="menu" class="choices" onKeyDown={(event) => walk(event, list.current)}>
        {props.items.map(({ icon: Drawn, ...item }) => (
          <button
            key={item.label}
            type="button"
            role="menuitem"
            data-choice
            class={`choice ${item.danger ? 'danger' : ''} ${item.apart ? 'apart' : ''}`}
            onClick={() => {
              props.onClose();
              item.onPick(props.anchor);
            }}
          >
            {Drawn ? <Drawn size={16} aria-hidden="true" /> : null}
            <span>{item.label}</span>
          </button>
        ))}
      </div>
    </Popover>
  );
}

export interface Option {
  value: string;
  label: string;
  color?: string | null;
  depth?: number;
}

/** The choices of a dropdown, with a search box when there are many. */
export function Options(props: {
  anchor: HTMLElement;
  label: string;
  options: Option[];
  value?: string;
  fit?: boolean;
  onPick: (option: Option) => void;
  onClose: () => void;
}) {
  const [typed, setTyped] = useState('');
  const list = useRef<HTMLDivElement>(null);
  const searches = props.options.length > 8;
  const wanted = typed.trim().toLowerCase();
  const shown = props.options.filter((option) => option.label.toLowerCase().includes(wanted));
  const pick = (option: Option) => {
    props.onClose();
    props.anchor.focus();
    props.onPick(option);
  };
  return (
    <Popover anchor={props.anchor} label={props.label} fit={props.fit} onClose={props.onClose}>
      <div ref={list} onKeyDown={(event) => walk(event, list.current)}>
        {searches ? (
          <label class="choice-search">
            <Search size={16} aria-hidden="true" />
            <input
              data-first
              type="text"
              placeholder="Search"
              aria-label={`Search ${props.label.toLowerCase()}`}
              value={typed}
              onInput={(event) => setTyped(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && shown[0]) pick(shown[0]);
              }}
            />
          </label>
        ) : null}
        <div role="listbox" aria-label={props.label} class="choices">
          {shown.map((option) => {
            const chosen = option.value === props.value;
            return (
              <button
                key={option.value}
                type="button"
                role="option"
                data-choice
                data-first={!searches && chosen ? true : undefined}
                aria-selected={chosen}
                class="choice"
                style={option.depth ? { paddingLeft: 12 + option.depth * 16 } : undefined}
                onClick={() => pick(option)}
              >
                {option.color === undefined ? null : <Dot color={option.color} />}
                <span>{option.label}</span>
                {chosen ? <CheckIcon size={16} aria-hidden="true" class="chosen" /> : null}
              </button>
            );
          })}
          {shown.length === 0 ? <p class="quiet choice-none">Nothing called that</p> : null}
        </div>
      </div>
    </Popover>
  );
}

export function Dropdown(props: {
  label: string;
  options: Option[];
  value: string;
  onChange: (value: string) => void;
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const chosen = props.options.find((option) => option.value === props.value);
  return (
    <>
      <button
        type="button"
        class="field dropdown"
        aria-haspopup="listbox"
        aria-expanded={anchor !== null}
        aria-label={`${props.label}: ${chosen?.label ?? 'none'}`}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        {chosen?.color === undefined ? null : <Dot color={chosen.color} />}
        <span>{chosen?.label ?? 'None'}</span>
        <ChevronDown size={16} aria-hidden="true" />
      </button>
      {anchor ? (
        <Options
          anchor={anchor}
          label={props.label}
          options={props.options}
          value={props.value}
          fit
          onPick={(option) => props.onChange(option.value)}
          onClose={() => setAnchor(null)}
        />
      ) : null}
    </>
  );
}

export function Dot(props: { color: string | null | undefined }) {
  return (
    <span
      class="dot"
      aria-hidden="true"
      style={props.color ? { background: props.color } : undefined}
    />
  );
}

/** A month to pick a day from. */
export function Calendar(props: { value: Date | null; onPick: (day: Date) => void }) {
  const [shown, setShown] = useState(() => {
    const from = props.value ?? new Date();
    return new Date(from.getFullYear(), from.getMonth(), 1);
  });
  const grid = useRef<HTMLDivElement>(null);
  const [year, month] = [shown.getFullYear(), shown.getMonth()];
  // Weeks start on Monday.
  const lead = (shown.getDay() + 6) % 7;
  const count = new Date(year, month + 1, 0).getDate();
  const turn = (by: number) => setShown(new Date(year, month + by, 1));
  const chosen = props.value ? toDay(props.value) : null;
  return (
    <div class="calendar">
      <div class="calendar-head">
        <IconButton icon={ChevronLeft} label="Previous month" onClick={() => turn(-1)} />
        <strong aria-live="polite">
          {shown.toLocaleDateString('en-GB', { month: 'long', year: 'numeric' })}
        </strong>
        <IconButton icon={ChevronRight} label="Next month" onClick={() => turn(1)} />
      </div>
      <div
        ref={grid}
        class="calendar-grid"
        onKeyDown={(event) => {
          const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[event.key];
          if (!by || !grid.current) return;
          event.preventDefault();
          const days = [...grid.current.querySelectorAll<HTMLElement>('button')];
          days[days.indexOf(document.activeElement as HTMLElement) + by]?.focus();
        }}
      >
        {['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'].map((name) => (
          <span key={name} class="calendar-name" aria-hidden="true">
            {name}
          </span>
        ))}
        {Array.from({ length: count }, (_, index) => {
          const day = new Date(year, month, index + 1);
          const today = daysAway(day) === 0;
          const selected = toDay(day) === chosen;
          return (
            <button
              key={index}
              type="button"
              data-first={selected || (!chosen && today) ? true : undefined}
              class={today ? 'today' : undefined}
              aria-pressed={selected}
              aria-label={day.toLocaleDateString('en-GB', {
                weekday: 'long',
                day: 'numeric',
                month: 'long',
              })}
              style={index === 0 ? { gridColumnStart: lead + 1 } : undefined}
              onClick={() => props.onPick(day)}
            >
              {index + 1}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** Text being typed over a stored value. What is typed stays put while the
 * workspace changes underneath, and is saved on leaving the field. */
export function useDraft(value: string, save: (text: string) => void) {
  const [draft, setDraft] = useState<string | null>(null);
  const latest = useRef({ draft, value, save });
  latest.current = { draft, value, save };
  const commit = () => {
    const { draft, value, save } = latest.current;
    latest.current.draft = null;
    setDraft(null);
    if (draft !== null && draft !== value) save(draft);
  };
  // Leaving by closing the pane, or the tab, still saves.
  useEffect(() => {
    const hidden = () => document.visibilityState === 'hidden' && commit();
    document.addEventListener('visibilitychange', hidden);
    return () => {
      document.removeEventListener('visibilitychange', hidden);
      const { draft, value, save } = latest.current;
      if (draft !== null && draft !== value) save(draft);
    };
  }, []);
  return {
    text: draft ?? value,
    type: (text: string) => {
      latest.current.draft = text;
      setDraft(text);
    },
    commit,
    drop: () => {
      latest.current.draft = null;
      setDraft(null);
    },
  };
}

/** A labelled line of text, saved on Enter or on leaving it. */
export function TextField(props: {
  label: string;
  value: string;
  placeholder?: string;
  onSave: (text: string) => void;
  mono?: boolean;
}) {
  const id = useId();
  const draft = useDraft(props.value, props.onSave);
  return (
    <div class="line">
      <label for={id}>{props.label}</label>
      <input
        id={id}
        type="text"
        class={`field ${props.mono ? 'mono' : ''}`}
        value={draft.text}
        placeholder={props.placeholder}
        onInput={(event) => draft.type(event.currentTarget.value)}
        onBlur={draft.commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') event.currentTarget.blur();
          if (event.key === 'Escape') {
            event.stopPropagation();
            draft.drop();
          }
        }}
      />
    </div>
  );
}

/** A text box as tall as its text. */
export function GrowingText(props: {
  value: string;
  label: string;
  class: string;
  placeholder?: string;
  /** One paragraph: Enter saves it rather than starting a line. */
  single?: boolean;
  onSave: (text: string) => void;
}) {
  const box = useRef<HTMLTextAreaElement>(null);
  const draft = useDraft(props.value, props.onSave);
  useLayoutEffect(() => {
    if (!box.current) return;
    box.current.style.height = 'auto';
    box.current.style.height = `${box.current.scrollHeight + 2}px`;
  }, [draft.text]);
  return (
    <textarea
      ref={box}
      rows={1}
      class={props.class}
      aria-label={props.label}
      placeholder={props.placeholder}
      value={draft.text}
      onInput={(event) =>
        draft.type(
          props.single
            ? event.currentTarget.value.replace(/\n/g, ' ')
            : event.currentTarget.value,
        )
      }
      onBlur={draft.commit}
      onKeyDown={(event) => {
        if (event.key === 'Enter' && (props.single || event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          event.currentTarget.blur();
        }
        if (event.key === 'Escape') {
          event.stopPropagation();
          event.currentTarget.blur();
        }
      }}
    />
  );
}

/** A question that has to be answered before something is lost. */
export function Ask(props: {
  title: string;
  text: string;
  confirm: string;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => box.current?.showModal(), []);
  return (
    <dialog ref={box} class="ask" onClose={props.onClose} aria-label={props.title}>
      <h2>{props.title}</h2>
      <p>{props.text}</p>
      <div class="buttons">
        <button type="button" class="button" onClick={() => box.current?.close()}>
          Cancel
        </button>
        <button
          type="button"
          class="button danger"
          onClick={() => {
            box.current?.close();
            props.onConfirm();
          }}
        >
          {props.confirm}
        </button>
      </div>
    </dialog>
  );
}

/** A name to type, for a new list or a renamed one. */
export function NameDialog(props: {
  title: string;
  value?: string;
  action: string;
  onName: (name: string) => void;
  onClose: () => void;
}) {
  const box = useRef<HTMLDialogElement>(null);
  const id = useId();
  const [name, setName] = useState(props.value ?? '');
  useEffect(() => box.current?.showModal(), []);
  return (
    <dialog ref={box} class="ask" onClose={props.onClose} aria-label={props.title}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!name.trim()) return;
          box.current?.close();
          props.onName(name.trim());
        }}
      >
        <h2>{props.title}</h2>
        <label for={id}>Name</label>
        <input
          id={id}
          type="text"
          class="field"
          autoFocus
          value={name}
          onInput={(event) => setName(event.currentTarget.value)}
        />
        <div class="buttons">
          <button type="button" class="button" onClick={() => box.current?.close()}>
            Cancel
          </button>
          <button type="submit" class="button primary" disabled={!name.trim()}>
            {props.action}
          </button>
        </div>
      </form>
    </dialog>
  );
}
