// The rules of a filter list or a board column. What can be asked, and how,
// is the core's catalogue; this lays it out.

import { CalendarDays, Plus, X } from 'lucide-preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { call } from '../client';
import { toDay } from '../format';
import type { Scope } from '../types';
import { edit, say } from './actions';
import { openPane, Pane } from './panes';
import { Calendar, Dropdown, IconButton, Options, Popover, type Option } from './parts';
import { go } from './router';

interface Rule {
  field: string;
  op: string;
  value?: string;
}

interface Definition {
  match: string;
  show: string;
  rules: Rule[];
}

interface Named {
  id: string;
  name: string;
}

interface Editor {
  name: string;
  definition: Definition;
  fields: { field: string; label: string; ops: { op: string; label: string; value: string }[] }[];
  lists: Named[];
  folders: Named[];
  columns: Named[];
  tags: string[];
}

type Of = { filterId?: string } | { scope: Scope; columnId: string };

const options = (named: Named[]): Option[] =>
  named.map(({ id, name }) => ({ value: id, label: name }));

/** Read once, as it opens: what is being written isn't changed underneath. */
export async function openRules(of: Of): Promise<void> {
  const editor = await edit<Editor>('view.rules', of);
  if (editor) openPane((close) => <RulesPane of={of} editor={editor} onClose={close} />);
}

function RulesPane(props: { of: Of; editor: Editor; onClose: () => void }) {
  const { of, editor } = props;
  const column = 'columnId' in of;
  const id = useId();
  const [name, setName] = useState(editor.name);
  const [show, setShow] = useState(editor.definition.show);
  const [match, setMatch] = useState(editor.definition.match);
  // Keyed, so taking one away leaves what is typed in the others.
  const next = useRef(0);
  const keyed = (rule: Rule) => ({ ...rule, key: next.current++ });
  const [rules, setRules] = useState(() => editor.definition.rules.map(keyed));
  const [said, setSaid] = useState<{ text?: string; count?: number; problem?: string } | null>(
    null,
  );
  const definition: Definition = {
    show,
    match,
    rules: rules.map(({ field, op, value }) => ({ field, op, value })),
  };
  const written = JSON.stringify(definition);
  useEffect(() => {
    let current = true;
    call<typeof said>('view.describeRules', { definition }).then(
      (answer) => current && setSaid(answer),
      () => undefined,
    );
    return () => void (current = false);
  }, [written]);

  const save = async () => {
    if (column) {
      const saved = await edit('column.rules', { scope: of.scope, id: of.columnId, definition });
      if (saved !== undefined) props.onClose();
      return;
    }
    const args = { id: of.filterId, name, definition };
    const saved = await edit<string>('filter.save', args);
    if (saved === undefined) return;
    props.onClose();
    if (!of.filterId) {
      go({ at: 'scope', view: 'outline', scope: { kind: 'filter', id: saved } });
      say({ text: `Added ${name}` });
    }
  };
  const change = (key: number, to: Partial<Rule>) =>
    setRules(rules.map((rule) => (rule.key === key ? { ...rule, ...to } : rule)));
  const unfinished = rules.length > 0 && said?.problem !== undefined;
  return (
    <Pane
      title={column ? `What goes in “${editor.name}”` : of.filterId ? 'Edit filter' : 'New filter'}
      onClose={props.onClose}
      foot={
        <>
          <button type="button" class="button" onClick={props.onClose}>
            Cancel
          </button>
          <button
            type="button"
            class="button primary"
            disabled={unfinished || (!column && !name.trim())}
            onClick={() => void save()}
          >
            Save
          </button>
        </>
      }
    >
      {column ? null : (
        <div class="line">
          <label for={id}>Name</label>
          <input
            id={id}
            type="text"
            class="field"
            autoFocus={!of.filterId}
            value={name}
            onInput={(event) => setName(event.currentTarget.value)}
          />
        </div>
      )}
      <div class="line">
        <span>Show</span>
        <Dropdown
          label="Show"
          value={show}
          options={[
            { value: 'open', label: 'Open tasks' },
            { value: 'done', label: 'Finished tasks' },
            { value: 'all', label: 'All tasks' },
          ]}
          onChange={setShow}
        />
      </div>
      {rules.length > 1 ? (
        <div class="line">
          <span>That match</span>
          <Dropdown
            label="That match"
            value={match}
            options={[
              { value: 'all', label: 'Every rule' },
              { value: 'any', label: 'Any rule' },
            ]}
            onChange={setMatch}
          />
        </div>
      ) : null}
      <ul class="rules">
        {rules.map((rule) => (
          <RuleLine
            key={rule.key}
            rule={rule}
            editor={editor}
            onChange={(to) => change(rule.key, to)}
            onRemove={() => setRules(rules.filter((other) => other.key !== rule.key))}
          />
        ))}
      </ul>
      <button
        type="button"
        class="button"
        onClick={() => setRules([...rules, keyed({ field: 'tag', op: 'has', value: '' })])}
      >
        <Plus size={16} aria-hidden="true" /> Add a rule
      </button>
      {said?.text ? (
        <p class="quiet" aria-live="polite">
          {column && rules.length === 0
            ? 'With no rules, cards are put here by hand.'
            : `${said.text}: ${said.count === 1 ? '1 now' : `${said.count} now`}`}
        </p>
      ) : null}
    </Pane>
  );
}

function RuleLine(props: {
  rule: Rule;
  editor: Editor;
  onChange: (to: Partial<Rule>) => void;
  onRemove: () => void;
}) {
  const { rule, editor } = props;
  const field = editor.fields.find((one) => one.field === rule.field);
  const op = field?.ops.find((one) => one.op === rule.op);
  const label = field?.label ?? rule.field;
  return (
    <li class="rule">
      <Dropdown
        label="Rule about"
        value={rule.field}
        options={editor.fields.map((one) => ({ value: one.field, label: one.label }))}
        onChange={(to) => {
          const first = editor.fields.find((one) => one.field === to)?.ops[0];
          if (first) props.onChange({ field: to, op: first.op, value: '' });
        }}
      />
      <Dropdown
        label={`${label}, how`}
        value={rule.op}
        options={(field?.ops ?? []).map((one) => ({ value: one.op, label: one.label }))}
        onChange={(to) => {
          const same = field?.ops.find((one) => one.op === to)?.value === op?.value;
          props.onChange(same ? { op: to } : { op: to, value: '' });
        }}
      />
      <IconButton icon={X} label={`Remove the rule about ${label.toLowerCase()}`} onClick={props.onRemove} />
      {op && op.value !== 'none' ? (
        <RuleValue
          kind={op.value}
          label={label}
          value={rule.value ?? ''}
          editor={editor}
          onChange={(value) => props.onChange({ value })}
        />
      ) : null}
    </li>
  );
}

function RuleValue(props: {
  kind: string;
  label: string;
  value: string;
  editor: Editor;
  onChange: (value: string) => void;
}) {
  const { kind, label, value, editor, onChange } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  if (kind === 'folder' || kind === 'column') {
    return (
      <Dropdown
        label={label}
        value={value}
        options={options(kind === 'folder' ? editor.folders : editor.columns)}
        onChange={onChange}
      />
    );
  }
  if (kind === 'lists') {
    const chosen = value.split(',').filter(Boolean);
    const left = editor.lists.filter((list) => !chosen.includes(list.id));
    return (
      <div class="chosen-lists">
        {chosen.map((id) => (
          <button
            key={id}
            type="button"
            class="button small"
            aria-label={`Take out ${editor.lists.find((list) => list.id === id)?.name ?? 'a deleted list'}`}
            onClick={() => onChange(chosen.filter((other) => other !== id).join(','))}
          >
            {editor.lists.find((list) => list.id === id)?.name ?? 'A deleted list'}
            <X size={12} aria-hidden="true" />
          </button>
        ))}
        {left.length ? (
          <button
            type="button"
            class="button small"
            onClick={(event) => setAnchor(event.currentTarget)}
          >
            <Plus size={12} aria-hidden="true" /> Add a list
          </button>
        ) : null}
        {anchor ? (
          <Options
            anchor={anchor}
            label="Lists"
            options={options(left)}
            onPick={(option) => onChange([...chosen, option.value].join(','))}
            onClose={() => setAnchor(null)}
          />
        ) : null}
      </div>
    );
  }
  if (kind === 'date') {
    const day = value ? new Date(`${value}T00:00`) : null;
    return (
      <>
        <button
          type="button"
          class="button rule-day"
          aria-label={`${label} day`}
          onClick={(event) => setAnchor(event.currentTarget)}
        >
          <CalendarDays size={16} aria-hidden="true" />
          {day
            ? day.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })
            : 'Pick a day'}
        </button>
        {anchor ? (
          <Popover anchor={anchor} label={`${label} day`} onClose={() => setAnchor(null)}>
            <Calendar
              value={day}
              onPick={(to) => {
                setAnchor(null);
                onChange(toDay(to));
              }}
            />
          </Popover>
        ) : null}
      </>
    );
  }
  const number = kind === 'number' || kind === 'days' || kind === 'minutes';
  return (
    <div class="together">
      <input
        type="text"
        class="field"
        inputMode={number ? 'numeric' : undefined}
        aria-label={`${label} value`}
        placeholder={
          { tag: 'Tag', days: 'Days', minutes: 'Minutes', number: 'Priority' }[kind] ?? 'Words'
        }
        value={value}
        onInput={(event) => onChange(event.currentTarget.value)}
      />
      {kind === 'tag' && editor.tags.length ? (
        <button
          type="button"
          class="button"
          onClick={(event) => setAnchor(event.currentTarget)}
        >
          Choose
        </button>
      ) : null}
      {anchor ? (
        <Options
          anchor={anchor}
          label="Tags"
          options={editor.tags.map((tag) => ({ value: tag, label: `#${tag}` }))}
          value={value}
          onPick={(option) => onChange(option.value)}
          onClose={() => setAnchor(null)}
        />
      ) : null}
    </div>
  );
}
