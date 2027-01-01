// A list's settings, and the lists that have been put away.

import { Plus, X } from 'lucide-preact';
import { useId, useState } from 'preact/hooks';
import { useView } from '../client';
import type { Sidebar } from '../types';
import { edit, say, undo } from './actions';
import { COLORS, ICONS, ListMark, useIcons } from './listicons';
import { askFirst, openPane, Pane } from './panes';
import { Dropdown, IconButton, Options, Switch, TextField, type Option } from './parts';
import { usePreference } from './preferences';

interface Need {
  away: boolean;
  ids: string[];
}

interface Settings {
  id: string;
  name: string;
  color: string | null;
  folderId: string | null;
  inbox: boolean;
  rootId: string | null;
  roots: { id: string; title: string }[];
  needs: Need[];
  conditions: { id: string; name: string; archived: boolean }[];
}

/** The folders, each under the one it is in, as a dropdown draws them. */
export function folderOptions(folders: Sidebar['folders']): Option[] {
  const under = (parent: string | null, depth: number): Option[] =>
    folders
      .filter((folder) => folder.parentId === parent)
      .flatMap((folder) => [
        { value: folder.id, label: folder.name, depth },
        ...under(folder.id, depth + 1),
      ]);
  return [{ value: '', label: 'No folder' }, ...under(null, 0)];
}

export const openListSettings = (id: string) =>
  openPane((close) => <ListSettings id={id} onClose={close} />);

function ListSettings(props: { id: string; onClose: () => void }) {
  const { data } = useView<Settings>('view.list', { id: props.id });
  const { data: side } = useView<Sidebar>('view.sidebar');
  const [icons, setIcons] = useIcons();
  const [usual, setUsual] = usePreference<string | null>('usualList', null);
  const colors = useId();
  const marks = useId();
  if (!data || !side) return null;
  const save = (change: Partial<Settings>) => {
    const { id, name, color, folderId, rootId } = { ...data, ...change };
    void edit('list.save', { id, name, color, folderId, rootId });
  };
  const icon = icons[data.id];
  return (
    <Pane title="List settings" onClose={props.onClose}>
      <TextField
        label="Name"
        value={data.name}
        onSave={(name) => name.trim() && save({ name: name.trim() })}
      />
      <div class="line">
        <span id={colors}>Colour</span>
        <div class="swatches" role="group" aria-labelledby={colors}>
          <button
            type="button"
            class="swatch"
            aria-label="No colour"
            aria-pressed={data.color === null}
            onClick={() => save({ color: null })}
          >
            <span class="dot" />
          </button>
          {COLORS.map(([name, hex]) => (
            <button
              key={hex}
              type="button"
              class="swatch"
              aria-label={name}
              aria-pressed={data.color?.toLowerCase() === hex}
              onClick={() => save({ color: hex })}
            >
              <span class="dot" style={{ background: hex }} />
            </button>
          ))}
        </div>
      </div>
      <div class="line top">
        <span id={marks}>Icon</span>
        <div class="swatches" role="group" aria-labelledby={marks}>
          <button
            type="button"
            class="swatch"
            aria-label="No icon"
            aria-pressed={!icon}
            onClick={() => {
              const { [data.id]: _, ...rest } = icons;
              setIcons(rest);
            }}
          >
            <span class="dot" />
          </button>
          {Object.entries(ICONS).map(([name, Drawn]) => (
            <button
              key={name}
              type="button"
              class="swatch"
              aria-label={name}
              title={name}
              aria-pressed={icon === name}
              onClick={() => setIcons({ ...icons, [data.id]: name })}
            >
              <Drawn size={16} aria-hidden="true" />
            </button>
          ))}
        </div>
      </div>
      {data.inbox ? null : (
        <div class="line">
          <span>Folder</span>
          <Dropdown
            label="Folder"
            value={data.folderId ?? ''}
            options={folderOptions(side.folders)}
            onChange={(to) => save({ folderId: to || null })}
          />
        </div>
      )}
      {data.roots.length ? (
        <div class="line">
          <span>Starts from</span>
          <Dropdown
            label="Starts from"
            value={data.rootId ?? ''}
            options={[
              { value: '', label: 'The whole list' },
              ...data.roots.map((task) => ({ value: task.id, label: task.title })),
            ]}
            onChange={(to) => save({ rootId: to || null })}
          />
        </div>
      ) : null}
      <NeedsLines settings={data} />
      {data.inbox ? null : (
        <Switch
          label="New tasks go here, not the Inbox"
          on={usual === data.id}
          onChange={(on) => setUsual(on ? data.id : null)}
        />
      )}
    </Pane>
  );
}

/** What every task in the list needs: each line any one of its conditions. */
function NeedsLines(props: { settings: Settings }) {
  const { id, needs, conditions } = props.settings;
  const [adding, setAdding] = useState<{ anchor: HTMLElement; to: number | null } | null>(null);
  const save = (next: Need[]) => void edit('list.needs', { id, needs: next });
  const named = (condition: string) =>
    conditions.find((one) => one.id === condition)?.name ?? 'a deleted condition';
  const change = (at: number, to: Need) =>
    save(needs.map((need, index) => (index === at ? to : need)));
  if (conditions.length === 0 && needs.length === 0) return null;
  const taken = adding?.to != null ? (needs[adding.to]?.ids ?? []) : needs.flatMap((one) => one.ids);
  return (
    <div class="line top">
      <span>Needs</span>
      <div class="stack">
        {needs.map((need, at) => (
          <div key={need.ids.join()} class="need">
            <Dropdown
              label={`${need.ids.map(named).join(' or ')}, needed or not`}
              value={need.away ? 'away' : 'with'}
              options={[
                { value: 'with', label: need.ids.map(named).join(' or ') },
                { value: 'away', label: `Not ${need.ids.map(named).join(' or ')}` },
              ]}
              onChange={(to) => change(at, { ...need, away: to === 'away' })}
            />
            <button
              type="button"
              class="button"
              onClick={(event) => setAdding({ anchor: event.currentTarget, to: at })}
            >
              Or
            </button>
            <IconButton
              icon={X}
              label={`Stop needing ${need.ids.map(named).join(' or ')}`}
              onClick={() => save(needs.filter((_, index) => index !== at))}
            />
          </div>
        ))}
        <button
          type="button"
          class="button"
          onClick={(event) => setAdding({ anchor: event.currentTarget, to: null })}
        >
          <Plus size={16} aria-hidden="true" /> Add a condition
        </button>
        {adding ? (
          <Options
            anchor={adding.anchor}
            label="Conditions"
            options={conditions
              .filter((one) => !one.archived && !taken.includes(one.id))
              .map((one) => ({ value: one.id, label: one.name }))}
            onPick={({ value }) => {
              if (adding.to === null) save([...needs, { away: false, ids: [value] }]);
              else change(adding.to, { ...needs[adding.to], ids: [...needs[adding.to].ids, value] });
            }}
            onClose={() => setAdding(null)}
          />
        ) : null}
      </div>
    </div>
  );
}

interface Shelf {
  lists: {
    id: string;
    name: string;
    color: string | null;
    archived: boolean;
    completed: boolean;
    open: number;
  }[];
  nested: { id: string; name: string; listName: string | null }[];
}

export const openShelf = () => openPane((close) => <ShelfPane onClose={close} />);

/** Deleting a list takes its tasks, so it asks; undo brings both back. */
export function askToDeleteList(list: { id: string; name: string }, gone?: () => void): void {
  askFirst(
    `Delete “${list.name}”?`,
    'Every task in it goes too.',
    'Delete',
    async () => {
      if ((await edit('list.delete', { id: list.id })) === undefined) return;
      gone?.();
      say({ text: `Deleted ${list.name}`, undo: () => void undo() });
    },
  );
}

function ShelfPane(props: { onClose: () => void }) {
  const { data } = useView<Shelf>('view.shelf');
  if (!data) return null;
  const line = (id: string, name: string, note: string, back: string, onBack: () => void) => (
    <li key={id}>
      <span class="shelf-name">{name}</span>
      <span class="quiet">{note}</span>
      <button type="button" class="button small" onClick={onBack}>
        {back}
      </button>
    </li>
  );
  const archived = data.lists.filter((list) => list.archived);
  const completed = data.lists.filter((list) => list.completed && !list.archived);
  return (
    <Pane title="Lists put away" onClose={props.onClose}>
      {archived.length + data.nested.length ? <h3>Archived</h3> : null}
      <ul class="people">
        {archived.map((list) => (
          <li key={list.id}>
            <span class="side-mark">
              <ListMark id={list.id} color={list.color} />
            </span>
            <span class="shelf-name">{list.name}</span>
            <button
              type="button"
              class="button small"
              onClick={() => void edit('list.restore', { id: list.id })}
            >
              Restore
            </button>
            <button type="button" class="button small danger" onClick={() => askToDeleteList(list)}>
              Delete
            </button>
          </li>
        ))}
        {data.nested.map((item) =>
          line(item.id, item.name, item.listName ? `in ${item.listName}` : '', 'Restore', () =>
            void edit('nested.archive', { id: item.id, on: false }),
          ),
        )}
      </ul>
      {completed.length ? <h3>Completed</h3> : null}
      <ul class="people">
        {completed.map((list) =>
          line(list.id, list.name, '', 'Reopen', () =>
            void edit('list.complete', { id: list.id, on: false }),
          ),
        )}
      </ul>
      {data.lists.length + data.nested.length === 0 ? <p class="quiet">Nothing here.</p> : null}
    </Pane>
  );
}
