// What can be done to a list, a folder, a nested list and a filter, from the
// sidebar and from the bar above what is open.

import {
  Archive,
  ArrowDown,
  ArrowUp,
  CircleCheck,
  Columns3,
  Ellipsis,
  EllipsisVertical,
  EyeOff,
  FolderInput,
  FolderPlus,
  ListChevronsDownUp,
  ListChevronsUpDown,
  ListPlus,
  Pencil,
  Pin,
  PinOff,
  RotateCcw,
  Settings2,
  SlidersHorizontal,
  SquareCheck,
  Star,
  StarOff,
  Trash2,
  Users,
} from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import type { ListItem, NestedItem, Outline, Scope, Sidebar } from '../types';
import { edit, remove, say, undo } from './actions';
import { askToDeleteList, folderOptions, openListSettings } from './listsettings';
import { askFirst, askName } from './panes';
import { IconButton, Menu, Options, type MenuItem } from './parts';
import { usePreference } from './preferences';
import { go, type Place } from './router';
import { openRules } from './rules';
import { askToLeave, openSharing } from './sharing';

/** Does it, then says so with the way back. */
async function did(text: string, method: string, args: unknown): Promise<boolean> {
  if ((await edit(method, args)) === undefined) return false;
  say({ text, undo: () => void undo() });
  return true;
}

/** Away from a list that isn't there any more, if it is what is open. */
function leave(id: string, place: Place): void {
  if (place.at !== 'scope') return;
  const { scope } = place;
  const open =
    (scope.kind === 'list' && (scope.listId === id || scope.entered === id)) ||
    (scope.kind === 'filter' && scope.id === id);
  if (open) go({ at: 'today' });
}

export function listItems(list: ListItem, side: Sidebar, place: Place): MenuItem[] {
  const settings = {
    label: 'List settings',
    icon: Settings2,
    onPick: () => openListSettings(list.id),
  };
  if (list.inbox) return [settings];
  const rank = side.priorities.indexOf(list.id);
  const prioritise = (position: number | null) =>
    void edit('list.prioritise', { id: list.id, position });
  const away = (text: string, method: string, args: object) =>
    void did(text, method, { id: list.id, ...args }).then((ok) => ok && leave(list.id, place));
  return [
    {
      label: 'Rename',
      icon: Pencil,
      onPick: () =>
        askName(
          'Rename list',
          'Rename',
          (name) => void edit('list.edit', { id: list.id, name, color: list.color }),
          list.name,
        ),
    },
    settings,
    { label: list.shared ? 'People' : 'Share', icon: Users, onPick: () => openSharing(list) },
    {
      label: 'Move up',
      icon: ArrowUp,
      apart: true,
      onPick: () => void edit('list.shift', { id: list.id, by: -1 }),
    },
    {
      label: 'Move down',
      icon: ArrowDown,
      onPick: () => void edit('list.shift', { id: list.id, by: 1 }),
    },
    ...(rank < 0
      ? [
          {
            label: 'Prioritise',
            icon: Star,
            onPick: () => prioritise(side.priorities.length + 1),
          },
        ]
      : [
          ...(rank > 0
            ? [{ label: 'Move up the priorities', icon: ArrowUp, onPick: () => prioritise(rank) }]
            : []),
          ...(rank < side.priorities.length - 1
            ? [
                {
                  label: 'Move down the priorities',
                  icon: ArrowDown,
                  onPick: () => prioritise(rank + 2),
                },
              ]
            : []),
          { label: 'Stop prioritising', icon: StarOff, onPick: () => prioritise(null) },
        ]),
    {
      label: 'Turn into a task',
      icon: SquareCheck,
      apart: true,
      onPick: () => away(`${list.name} is now a task in the Inbox`, 'list.toTask', {}),
    },
    {
      label: 'Complete',
      icon: CircleCheck,
      onPick: () => away(`Completed ${list.name}`, 'list.complete', { on: true }),
    },
    {
      label: 'Archive',
      icon: Archive,
      onPick: () => away(`Archived ${list.name}`, 'list.archive', {}),
    },
    list.shared
      ? // An owner stops sharing first, so nobody is left in an empty list;
        // the core refuses a delete until then.
        {
          label: list.owned ? 'Stop sharing to delete' : 'Leave the list',
          icon: Trash2,
          danger: true,
          onPick: () => (list.owned ? openSharing(list) : askToLeave(list)),
        }
      : {
          label: 'Delete',
          icon: Trash2,
          danger: true,
          onPick: () => askToDeleteList(list, () => leave(list.id, place)),
        },
  ];
}

export function nestedItems(item: NestedItem, place: Place): MenuItem[] {
  const away = (text: string, method: string, args: object) =>
    void did(text, method, { id: item.id, ...args }).then((ok) => ok && leave(item.id, place));
  return [
    {
      label: 'Rename',
      icon: Pencil,
      onPick: () =>
        askName(
          'Rename list',
          'Rename',
          (title) => void edit('task.edit', { id: item.id, patch: { title } }),
          item.name,
        ),
    },
    {
      label: item.pinned ? 'Unpin' : 'Pin to the top',
      icon: item.pinned ? PinOff : Pin,
      onPick: () => void edit('nested.pin', { id: item.id, on: !item.pinned }),
    },
    {
      label: 'Take out as a list',
      icon: ListPlus,
      apart: true,
      onPick: () => void takeOut(item.id, item.name),
    },
    {
      label: 'Turn into a task',
      icon: SquareCheck,
      onPick: () => away(`${item.name} is now a task`, 'task.kind', { kind: 'task' }),
    },
    {
      label: item.done ? 'Reopen' : 'Complete',
      icon: item.done ? RotateCcw : CircleCheck,
      onPick: () =>
        void did(`${item.done ? 'Reopened' : 'Completed'} ${item.name}`, 'task.status', {
          id: item.id,
          status: item.done ? 'open' : 'completed',
        }),
    },
    {
      label: 'Archive',
      icon: Archive,
      onPick: () => away(`Archived ${item.name}`, 'nested.archive', { on: true }),
    },
    {
      label: 'Delete',
      icon: Trash2,
      danger: true,
      onPick: () =>
        void remove({ id: item.id, title: item.name }).then((ok) => ok && leave(item.id, place)),
    },
  ];
}

/** A task and everything beneath it, out of its list and into the sidebar. */
export async function takeOut(id: string, name: string): Promise<void> {
  const list = await edit<string>('task.extract', { id });
  if (!list) return;
  go({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: list } });
  say({ text: `${name} is now a list`, undo: () => void undo().then(() => go({ at: 'today' })) });
}

export function filterItems(
  filter: Sidebar['filters'][number],
  side: Sidebar,
  place: Place,
): MenuItem[] {
  const at = side.filters.findIndex((one) => one.id === filter.id);
  const move = (index: number) => void edit('filter.move', { id: filter.id, index });
  return [
    {
      label: 'Edit the rules',
      icon: SlidersHorizontal,
      onPick: () => void openRules({ filterId: filter.id }),
    },
    {
      label: 'Rename',
      icon: Pencil,
      onPick: () =>
        askName(
          'Rename filter',
          'Rename',
          (name) => void edit('filter.rename', { id: filter.id, name }),
          filter.name,
        ),
    },
    ...(at > 0 ? [{ label: 'Move up', icon: ArrowUp, onPick: () => move(at - 1) }] : []),
    ...(at < side.filters.length - 1
      ? [{ label: 'Move down', icon: ArrowDown, onPick: () => move(at + 1) }]
      : []),
    {
      label: 'Delete',
      icon: Trash2,
      danger: true,
      apart: true,
      onPick: () =>
        void did(`Deleted ${filter.name}`, 'filter.delete', { id: filter.id }).then(
          (ok) => ok && leave(filter.id, place),
        ),
    },
  ];
}

/** The three dots at the end of a sidebar row. */
export function RowMenu(props: { name: string; items: MenuItem[] }) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <IconButton
        icon={EllipsisVertical}
        label={`Options for ${props.name}`}
        class="side-menu"
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor ? (
        <Menu
          anchor={anchor}
          label={`Options for ${props.name}`}
          items={props.items}
          onClose={() => setAnchor(null)}
        />
      ) : null}
    </>
  );
}

export function FolderMenu(props: {
  folder: Sidebar['folders'][number];
  side: Sidebar;
  onList: (folderId: string) => void;
}) {
  const { folder, side } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [moving, setMoving] = useState<HTMLElement | null>(null);
  const label = `Options for ${folder.name}`;
  const items: MenuItem[] = [
    { label: 'New list in it', icon: ListPlus, onPick: () => props.onList(folder.id) },
    {
      label: 'New folder in it',
      icon: FolderPlus,
      onPick: () =>
        askName(
          'New folder',
          'Add',
          (name) => void edit('folder.add', { name, folderId: folder.id }),
        ),
    },
    {
      label: 'Rename',
      icon: Pencil,
      apart: true,
      onPick: () =>
        askName(
          'Rename folder',
          'Rename',
          (name) => void edit('folder.rename', { id: folder.id, name }),
          folder.name,
        ),
    },
    { label: 'Move to a folder', icon: FolderInput, onPick: () => setMoving(anchor) },
    {
      label: 'Move up',
      icon: ArrowUp,
      onPick: () => void edit('folder.shift', { id: folder.id, by: -1 }),
    },
    {
      label: 'Move down',
      icon: ArrowDown,
      onPick: () => void edit('folder.shift', { id: folder.id, by: 1 }),
    },
    {
      label: 'Delete',
      icon: Trash2,
      danger: true,
      apart: true,
      onPick: () =>
        askFirst(
          `Delete “${folder.name}”?`,
          'Folders in it go too. The lists are kept, out of any folder.',
          'Delete',
          () => void did(`Deleted ${folder.name}`, 'folder.delete', { id: folder.id }),
        ),
    },
  ];
  return (
    <>
      <IconButton
        icon={EllipsisVertical}
        label={label}
        class="side-menu"
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor && !moving ? (
        <Menu anchor={anchor} label={label} items={items} onClose={() => setAnchor(null)} />
      ) : null}
      {moving ? (
        <FolderChoice
          anchor={moving}
          folder={folder}
          side={side}
          onClose={() => setMoving(null)}
        />
      ) : null}
    </>
  );
}

/** The folders one can go in: the core leaves out itself and those inside it. */
function FolderChoice(props: {
  anchor: HTMLElement;
  folder: Sidebar['folders'][number];
  side: Sidebar;
  onClose: () => void;
}) {
  const { folder } = props;
  const { data } = useView<{ parents: { id: string }[] }>('view.folder', { id: folder.id });
  if (!data) return null;
  const allowed = new Set(['', ...data.parents.map((one) => one.id)]);
  return (
    <Options
      anchor={props.anchor}
      label="Folders"
      value={folder.parentId ?? ''}
      options={folderOptions(props.side.folders).filter((one) => allowed.has(one.value))}
      onPick={({ value }) =>
        void edit('folder.place', { id: folder.id, folderId: value || null, beforeId: null })
      }
      onClose={props.onClose}
    />
  );
}

/** What can be done to whatever is open, and to how it is drawn. */
export function ScopeMenu(props: { place: Place }) {
  const { place } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const { data: side } = useView<Sidebar>('view.sidebar');
  const [folded, setFolded] = usePreference<string[]>('folded', []);
  const [hideLater, setHideLater] = usePreference('hideLater', false);
  if (place.at !== 'scope' || !side) return null;
  const { scope, view } = place;

  const fold = async (shut: boolean) => {
    const outline = await edit<Outline>('view.scope', scope);
    if (!outline) return;
    const parents = outline.rows.filter((row) => row.hasChildren).map((row) => row.id);
    const others = folded.filter((id) => !parents.includes(id));
    setFolded(shut ? [...others, ...parents] : others);
  };
  const items: MenuItem[] = [];
  if (view === 'outline' && scope.kind === 'list') {
    items.push(
      { label: 'Fold all', icon: ListChevronsDownUp, onPick: () => void fold(true) },
      { label: 'Unfold all', icon: ListChevronsUpDown, onPick: () => void fold(false) },
    );
  }
  if (view === 'outline') {
    items.push({
      label: hideLater ? 'Show tasks that start later' : 'Hide tasks that start later',
      icon: EyeOff,
      onPick: () => setHideLater(!hideLater),
    });
  }
  if (view === 'board') items.push(...boardItems(scope));
  const own = ofScope(scope, side, place);
  if (own[0] && items.length) own[0] = { ...own[0], apart: true };
  items.push(...own);
  if (!items.length) return null;
  return (
    <>
      <IconButton
        icon={Ellipsis}
        label="Options"
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor ? (
        <Menu anchor={anchor} label="Options" items={items} onClose={() => setAnchor(null)} />
      ) : null}
    </>
  );
}

function ofScope(scope: Scope, side: Sidebar, place: Place): MenuItem[] {
  if (scope.kind === 'filter') {
    const filter = side.filters.find((one) => one.id === scope.id);
    return filter ? filterItems(filter, side, place) : [];
  }
  if (scope.kind !== 'list') return [];
  if (scope.entered) {
    const item = side.nested.find((one) => one.id === scope.entered);
    return item ? nestedItems(item, place) : [];
  }
  const list = side.lists.find((one) => one.id === scope.listId);
  return list ? listItems(list, side, place) : [];
}

const boardItems = (scope: Scope): MenuItem[] => [
  {
    label: 'Add a column',
    icon: Columns3,
    onPick: () =>
      askName('New column', 'Add', (name) => void edit('column.add', { scope, name })),
  },
  {
    label: 'Use these columns for every board',
    icon: Columns3,
    onPick: () =>
      void did('Every board without its own columns has these', 'columns.default', { scope }),
  },
  {
    label: 'Go back to the usual columns',
    icon: RotateCcw,
    onPick: () => void did('Back to the usual columns', 'columns.reset', { scope }),
  },
];
