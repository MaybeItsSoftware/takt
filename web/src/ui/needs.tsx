// What has to hold before a task can be done: groups of conditions, any one
// of a group meeting it.

import { Check, Plus, Search } from 'lucide-preact';
import { useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import type { Conditions, Need, TaskDetail } from '../types';
import { edit } from './actions';
import { Popover } from './parts';

/** "Home or Gym", "Not Raining". */
export function groupText(group: Need[]): string {
  const text = group.map((need) => (need.not ? `not ${need.name}` : need.name)).join(' or ');
  return text.charAt(0).toUpperCase() + text.slice(1);
}

const member = (need: Pick<Need, 'id' | 'not'>) => (need.not ? `!${need.id}` : need.id);

export function Needs(props: { task: TaskDetail }) {
  const { task } = props;
  const save = (at: number, group: string[]) => {
    const groups = task.groups.map((one) => one.map(member));
    groups.splice(at, 1, group);
    if (JSON.stringify(groups.filter((one) => one.length)) !== JSON.stringify(task.groups.map((one) => one.map(member)))) {
      void edit('needs.set', { id: task.id, groups });
    }
  };
  return (
    <div class="line tall">
      <span>Needs</span>
      <div class="stack">
        {task.groups.map((group, at) => (
          <Group key={group.map(member).join()} group={group} onSave={(next) => save(at, next)} />
        ))}
        <Group key="new" group={[]} onSave={(next) => save(task.groups.length, next)} />
      </div>
    </div>
  );
}

function Group(props: { group: Need[]; onSave: (group: string[]) => void }) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const empty = props.group.length === 0;
  return (
    <>
      <button
        type="button"
        class="button choose"
        aria-haspopup="dialog"
        aria-expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        {empty ? <Plus size={16} aria-hidden="true" /> : null}
        <span>{empty ? 'Add a condition' : groupText(props.group)}</span>
      </button>
      {anchor ? (
        <ConditionPicker
          anchor={anchor}
          label="Any of these"
          held={props.group.map(member)}
          negatable
          onDone={(held) => {
            setAnchor(null);
            props.onSave(held);
          }}
        />
      ) : null}
    </>
  );
}

/** Conditions ticked from their headings, handed over together on closing.
 * `held` are ids, `!` before one that must not hold. */
export function ConditionPicker(props: {
  anchor: HTMLElement;
  label: string;
  held: string[];
  negatable?: boolean;
  /** Not offered: the condition being edited, or devices. */
  without?: (id: string, device: boolean) => boolean;
  onDone: (held: string[]) => void;
}) {
  const { data } = useView<Conditions>('view.conditions');
  const [held, setHeld] = useState(props.held);
  const [typed, setTyped] = useState('');
  const list = useRef<HTMLDivElement>(null);
  const wanted = typed.trim().toLowerCase();
  const sections = (data?.sections ?? [])
    .map((section) => ({
      ...section,
      conditions: section.conditions.filter(
        (one) => one.name.toLowerCase().includes(wanted) && !props.without?.(one.id, section.device),
      ),
    }))
    .filter((section) => section.conditions.length > 0);
  const exact = sections.some((section) =>
    section.conditions.some((one) => one.name.toLowerCase() === wanted),
  );
  const make = async () => {
    const id = await edit<string>('condition.add', { name: typed.trim(), category: null });
    if (!id) return;
    setHeld((now) => [...now, id]);
    setTyped('');
  };
  const toggle = (id: string) =>
    setHeld((now) =>
      now.some((one) => one === id || one === `!${id}`)
        ? now.filter((one) => one !== id && one !== `!${id}`)
        : [...now, id],
    );
  return (
    <Popover anchor={props.anchor} label={props.label} onClose={() => props.onDone(held)}>
      <div class="condition-picker" ref={list}>
        <label class="choice-search">
          <Search size={16} aria-hidden="true" />
          <input
            data-first
            type="text"
            placeholder="Search or add"
            aria-label="Search conditions or add one"
            value={typed}
            onInput={(event) => setTyped(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key !== 'Enter' || !wanted) return;
              const first = sections[0]?.conditions[0];
              if (first) {
                toggle(first.id);
                setTyped('');
              } else void make();
            }}
          />
        </label>
        <div class="choices">
          {sections.map((section) => (
            <div key={section.title} role="group" aria-label={section.title}>
              <h3>{section.title}</h3>
              {section.conditions.map((one) => {
                const not = held.includes(`!${one.id}`);
                const on = not || held.includes(one.id);
                return (
                  <div key={one.id} class="condition-choice">
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={on}
                      class="choice"
                      onClick={() => toggle(one.id)}
                    >
                      <span>{one.name}</span>
                      {on ? <Check size={16} aria-hidden="true" class="chosen" /> : null}
                    </button>
                    {on && props.negatable ? (
                      <button
                        type="button"
                        class="button small"
                        aria-pressed={not}
                        aria-label={`Not ${one.name}`}
                        onClick={() =>
                          setHeld((now) =>
                            now.map((id) =>
                              id === one.id ? `!${id}` : id === `!${one.id}` ? one.id : id,
                            ),
                          )
                        }
                      >
                        Not
                      </button>
                    ) : null}
                  </div>
                );
              })}
            </div>
          ))}
          {wanted && !exact ? (
            <button type="button" class="choice" onClick={() => void make()}>
              <Plus size={16} aria-hidden="true" />
              <span>Add “{typed.trim()}”</span>
            </button>
          ) : null}
        </div>
      </div>
      <div class="picker-foot">
        <button type="button" class="button primary" onClick={() => props.onDone(held)}>
          Done
        </button>
      </div>
    </Popover>
  );
}
