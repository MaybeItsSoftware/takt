// What can hold where you are, and what each says: named, filed under
// headings, put in order, merged; what each day starts with; and places.

import {
  Archive,
  ArrowDown,
  ArrowUp,
  EllipsisVertical,
  MapPin,
  Merge,
  Pencil,
  X,
} from 'lucide-preact';
import { useId, useState } from 'preact/hooks';
import { useView } from '../client';
import type { Condition, Conditions, PlaceRow } from '../types';
import { edit, say, undo } from './actions';
import { Ask, Dropdown, IconButton, Menu, NameDialog, Options, Switch } from './parts';
import { ConditionPicker } from './needs';
import { openTask } from './router';

type Section = Conditions['sections'][number];

const DEVICES = [
  { value: '', label: 'No device' },
  { value: 'laptop', label: 'This is a laptop' },
  { value: 'phone', label: 'This is a phone' },
  { value: 'tablet', label: 'This is a tablet' },
];
const NEW_HEADING = '+';

export function ConditionsPage() {
  const { data } = useView<Conditions>('view.conditions');
  const [archive, setArchive] = useState(false);
  if (!data) return null;
  const all = data.sections.flatMap((section) => section.conditions);
  return (
    <div class="page conditions">
      <AddCondition categories={data.categories} />
      {all.length === 0 ? <p class="empty">No conditions yet.</p> : null}
      {data.sections.map((section, at) => (
        <SectionOf
          key={section.title}
          section={section}
          first={at === 0 || data.sections[at - 1].device}
          last={at === data.sections.length - 1}
          all={all}
          categories={data.categories}
        />
      ))}
      <DayStart data={data} all={all} />
      <Places />
      {data.archived.length > 0 ? (
        <section>
          <button
            type="button"
            class="button"
            aria-expanded={archive}
            onClick={() => setArchive(!archive)}
          >
            {archive ? 'Hide archived' : `Show ${data.archived.length} archived`}
          </button>
          {archive
            ? data.archived.map((one) => (
                <div key={one.id} class="condition-head">
                  <span class="condition-open">
                    <span>{one.name}</span>
                  </span>
                  <button
                    type="button"
                    class="button"
                    onClick={() => void edit('condition.edit', { id: one.id, archived: false })}
                  >
                    Restore
                  </button>
                </div>
              ))
            : null}
        </section>
      ) : null}
    </div>
  );
}

const headings = (categories: string[]) => [
  { value: '', label: 'No heading' },
  ...categories.map((name) => ({ value: name, label: name })),
  { value: NEW_HEADING, label: 'New heading' },
];

/** The heading a condition goes under: one there is, or a new one. */
function Heading(props: {
  value: string;
  categories: string[];
  onChange: (category: string | null) => void;
}) {
  const [naming, setNaming] = useState(false);
  const known = props.value && !props.categories.includes(props.value);
  return (
    <>
      <Dropdown
        label="Heading"
        value={props.value}
        options={headings(known ? [...props.categories, props.value] : props.categories)}
        onChange={(value) =>
          value === NEW_HEADING ? setNaming(true) : props.onChange(value || null)
        }
      />
      {naming ? (
        <NameDialog
          title="New heading"
          action="Use it"
          onName={props.onChange}
          onClose={() => setNaming(false)}
        />
      ) : null}
    </>
  );
}

function AddCondition(props: { categories: string[] }) {
  const [name, setName] = useState('');
  const [category, setCategory] = useState('');
  return (
    <form
      class="condition-add"
      onSubmit={async (event) => {
        event.preventDefault();
        if (!name.trim()) return;
        const made = await edit('condition.add', {
          name: name.trim(),
          category: category || null,
        });
        if (made !== undefined) setName('');
      }}
    >
      <input
        type="text"
        class="field"
        aria-label="New condition"
        placeholder="New condition"
        value={name}
        onInput={(event) => setName(event.currentTarget.value)}
      />
      <Heading
        value={category}
        categories={props.categories}
        onChange={(next) => setCategory(next ?? '')}
      />
      <button type="submit" class="button primary" disabled={!name.trim()}>
        Add
      </button>
    </form>
  );
}

function SectionOf(props: {
  section: Section;
  first: boolean;
  last: boolean;
  all: Condition[];
  categories: string[];
}) {
  const { section } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [naming, setNaming] = useState(false);
  const shift = (by: number) => void edit('category.shift', { category: section.category, by });
  const items = [
    ...(props.first ? [] : [{ label: 'Move up', icon: ArrowUp, onPick: () => shift(-1) }]),
    ...(props.last ? [] : [{ label: 'Move down', icon: ArrowDown, onPick: () => shift(1) }]),
    // Location is the core's own heading, and a place stays one.
    ...(section.category === 'Location'
      ? []
      : [{ label: 'Rename', icon: Pencil, onPick: () => setNaming(true) }]),
  ];
  return (
    <section>
      <div class="section-head">
        <h2>{section.title}</h2>
        {section.device || items.length === 0 ? null : (
          <IconButton
            icon={EllipsisVertical}
            label={`Options for the heading ${section.title}`}
            expanded={anchor !== null}
            onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
          />
        )}
      </div>
      {section.conditions.map((one, at) => (
        <ConditionRow
          key={one.id}
          condition={one}
          section={section}
          first={at === 0}
          last={at === section.conditions.length - 1}
          all={props.all}
          categories={props.categories}
        />
      ))}
      {anchor ? (
        <Menu
          anchor={anchor}
          label={`Options for the heading ${section.title}`}
          items={items}
          onClose={() => setAnchor(null)}
        />
      ) : null}
      {naming ? (
        <NameDialog
          title="Rename the heading"
          value={section.category ?? ''}
          action="Rename"
          onName={(to) => void edit('category.rename', { from: section.category, to })}
          onClose={() => setNaming(false)}
        />
      ) : null}
    </section>
  );
}

const count = (tasks: number) => `${tasks} ${tasks === 1 ? 'task' : 'tasks'}`;

function ConditionRow(props: {
  condition: Condition;
  section: Section;
  first: boolean;
  last: boolean;
  all: Condition[];
  categories: string[];
}) {
  const { condition: one } = props;
  const [open, setOpen] = useState(false);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [merging, setMerging] = useState<HTMLElement | null>(null);
  const [naming, setNaming] = useState(false);
  const id = useId();
  const shift = (by: number) => void edit('condition.shift', { id: one.id, by });
  const merge = async (into: Condition) => {
    const tasks = await edit<number>('condition.merge', { from: one.id, into: into.id });
    if (tasks === undefined) return;
    say({ text: `Merged ${one.name} into ${into.name}`, undo: () => void undo() });
  };
  const archive = async () => {
    if ((await edit('condition.edit', { id: one.id, archived: true })) === undefined) return;
    say({ text: `Archived ${one.name}`, undo: () => void undo() });
  };
  return (
    <div class="condition">
      <div class="condition-head">
        <button
          type="button"
          class="condition-open"
          aria-expanded={open}
          aria-controls={id}
          onClick={() => setOpen(!open)}
        >
          <span>{one.name}</span>
          {one.openTasks > 0 ? <span>{count(one.openTasks)}</span> : null}
        </button>
        <IconButton
          icon={EllipsisVertical}
          label={`Options for ${one.name}`}
          expanded={anchor !== null}
          onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
        />
      </div>
      {open ? (
        <div class="condition-body" id={id}>
          <ConditionBody {...props} />
        </div>
      ) : null}
      {anchor && !merging ? (
        <Menu
          anchor={anchor}
          label={`Options for ${one.name}`}
          items={[
            { label: 'Rename', icon: Pencil, onPick: () => setNaming(true) },
            ...(props.first
              ? []
              : [{ label: 'Move up', icon: ArrowUp, onPick: () => shift(-1) }]),
            ...(props.last
              ? []
              : [{ label: 'Move down', icon: ArrowDown, onPick: () => shift(1) }]),
            ...(props.all.length > 1
              ? [
                  {
                    label: 'Merge into another',
                    icon: Merge,
                    apart: true,
                    onPick: () => setMerging(anchor),
                  },
                ]
              : []),
            { label: 'Archive', icon: Archive, onPick: () => void archive() },
          ]}
          onClose={() => setAnchor(null)}
        />
      ) : null}
      {merging ? (
        <Options
          anchor={merging}
          label={`Merge ${one.name} into`}
          options={props.all
            .filter((other) => other.id !== one.id)
            .map((other) => ({ value: other.id, label: other.name }))}
          onPick={(into) => {
            const other = props.all.find((each) => each.id === into.value);
            if (other) void merge(other);
          }}
          onClose={() => setMerging(null)}
        />
      ) : null}
      {naming ? (
        <NameDialog
          title={`Rename ${one.name}`}
          value={one.name}
          action="Rename"
          onName={(name) => void edit('condition.edit', { id: one.id, name })}
          onClose={() => setNaming(false)}
        />
      ) : null}
    </div>
  );
}

function ConditionBody(props: {
  condition: Condition;
  section: Section;
  all: Condition[];
  categories: string[];
}) {
  const { condition: one, section, all } = props;
  const { data: tasks } = useView<{ id: string; title: string; listName: string }[]>(
    'view.conditionTasks',
    { id: one.id },
  );
  return (
    <>
      {section.device ? null : (
        <>
          <div class="line">
            <span>Heading</span>
            <Heading
              value={section.category ?? ''}
              categories={props.categories}
              onChange={(category) => void edit('condition.file', { id: one.id, category })}
            />
          </div>
          <div class="line">
            <span>Provides</span>
            <PickConditions
              label={`What ${one.name} provides`}
              held={one.provides}
              all={all}
              without={(id, device) => id === one.id || device}
              onDone={(provides) => void edit('condition.provides', { id: one.id, provides })}
            />
          </div>
        </>
      )}
      <div class="line">
        <span>Device</span>
        <Dropdown
          label="Device"
          value={one.device ?? ''}
          options={DEVICES}
          onChange={(kind) => void edit('condition.device', { id: one.id, kind: kind || null })}
        />
      </div>
      {tasks && tasks.length > 0 ? (
        <div class="line tall">
          <span>Needed by</span>
          <div class="stack">
            {tasks.map((task) => (
              <button
                key={task.id}
                type="button"
                class="button choose"
                onClick={() => openTask(task.id)}
              >
                <span>{task.title}</span>
                <small>{task.listName}</small>
              </button>
            ))}
          </div>
        </div>
      ) : null}
    </>
  );
}

/** A set of conditions, said as their names on the button that changes it. */
function PickConditions(props: {
  label: string;
  held: string[];
  all: Condition[];
  without?: (id: string, device: boolean) => boolean;
  onDone: (ids: string[]) => void;
}) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const names = props.held
    .map((id) => props.all.find((one) => one.id === id)?.name)
    .filter(Boolean)
    .join(', ');
  return (
    <>
      <button
        type="button"
        class="button choose"
        aria-haspopup="dialog"
        aria-expanded={anchor !== null}
        aria-label={`${props.label}: ${names || 'nothing'}`}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        <span>{names || 'Nothing'}</span>
      </button>
      {anchor ? (
        <ConditionPicker
          anchor={anchor}
          label={props.label}
          held={props.held}
          without={props.without}
          onDone={(ids) => {
            setAnchor(null);
            if ([...ids].sort().join() !== [...props.held].sort().join()) props.onDone(ids);
          }}
        />
      ) : null}
    </>
  );
}

function DayStart(props: { data: Conditions; all: Condition[] }) {
  const { dayStart } = props.data;
  return (
    <section class="day-start">
      <div class="section-head">
        <h2>Each day</h2>
      </div>
      <Switch
        label="Start each day afresh"
        on={dayStart.resets}
        onChange={(resets) => void edit('dayStart.set', { resets })}
      />
      {dayStart.resets ? (
        <div class="line">
          <span>Starts with</span>
          <PickConditions
            label="What each day starts with"
            held={dayStart.conditionIds}
            all={props.all}
            without={(_, device) => device}
            onDone={(conditionIds) => void edit('dayStart.set', { conditionIds })}
          />
        </div>
      ) : null}
      <div class="line">
        <span>Day changes at</span>
        <Dropdown
          label="Day changes at"
          value={String(dayStart.hour)}
          options={Array.from({ length: 24 }, (_, hour) => ({
            value: String(hour),
            label: `${String(hour).padStart(2, '0')}:00`,
          }))}
          onChange={(hour) => void edit('dayStart.set', { hour: Number(hour) })}
        />
      </div>
    </section>
  );
}

function Places() {
  const { data } = useView<PlaceRow[]>('view.places');
  const [typed, setTyped] = useState('');
  const [leaving, setLeaving] = useState<PlaceRow | null>(null);
  const add = async (text: string) => {
    if ((await edit('place.add', { text })) !== undefined) setTyped('');
  };
  return (
    <section>
      <div class="section-head">
        <h2>Places</h2>
      </div>
      {(data ?? []).map((place) => (
        <div key={place.id} class="condition">
          <div class="condition-head">
            <span class="condition-open">
              <span>{place.name}</span>
              {place.tasks.length > 0 ? <span>{count(place.tasks.length)}</span> : null}
            </span>
            {place.latitude !== null ? (
              <a
                class="icon-button"
                aria-label={`Show ${place.name} on a map`}
                title={`Show ${place.name} on a map`}
                target="_blank"
                rel="noopener noreferrer"
                href={`https://www.openstreetmap.org/?mlat=${place.latitude}&mlon=${place.longitude}#map=17/${place.latitude}/${place.longitude}`}
              >
                <MapPin size={16} aria-hidden="true" />
              </a>
            ) : null}
            <IconButton
              icon={X}
              label={`Delete ${place.name}`}
              onClick={() => setLeaving(place)}
            />
          </div>
        </div>
      ))}
      {leaving ? (
        <Ask
          title={`Delete ${leaving.name}?`}
          text="Its tasks stay, without the place. This can’t be undone."
          confirm="Delete"
          onConfirm={() => void edit('place.delete', { id: leaving.id })}
          onClose={() => setLeaving(null)}
        />
      ) : null}
      <form
        class="condition-add"
        onSubmit={(event) => {
          event.preventDefault();
          if (typed.trim()) void add(typed.trim());
        }}
      >
        <input
          type="text"
          class="field"
          aria-label="New place"
          placeholder="A name, with a map link if it is one spot"
          value={typed}
          onInput={(event) => setTyped(event.currentTarget.value)}
        />
        <button type="submit" class="button" disabled={!typed.trim()}>
          Add
        </button>
      </form>
    </section>
  );
}
