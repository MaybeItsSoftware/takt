// The lists in the sidebar: priorities, pinned and filter lists, then the
// folders. Each can be dragged to where it belongs, and a task dropped on a
// list goes in it.

import { Archive, ChevronDown, ChevronRight, Filter, Plus, Users } from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import type { ListItem, NestedItem, Sidebar } from '../types';
import { edit } from './actions';
import { useDrag, type Drop } from './drag';
import { ListMark } from './listicons';
import { FolderMenu, filterItems, listItems, nestedItems, RowMenu } from './listmenus';
import { openShelf } from './listsettings';
import { askName } from './panes';
import { IconButton, Menu } from './parts';
import { usePreference } from './preferences';
import type { Place } from './router';
import { openRules } from './rules';
import { openJoin } from './sharing';

/** The list a task is being dragged over, said by whoever is dragging it. */
let over: string | null = null;
const watchers = new Set<() => void>();
export function setTaskOver(list: string | null): void {
  if (over === list) return;
  over = list;
  watchers.forEach((watcher) => watcher());
}
function useTaskOver(): string | null {
  const [, draw] = useState(0);
  useEffect(() => {
    const watcher = () => draw((count) => count + 1);
    watchers.add(watcher);
    return () => void watchers.delete(watcher);
  }, []);
  return over;
}

/** The list a drop from elsewhere is on, if it is on one. */
export const listUnder = (drop: Drop | null): string | null =>
  drop && ['lists', 'priorities'].includes(drop.zone)
    ? (drop.onto?.match(/^(?:list|priority):(.+)$/)?.[1] ?? null)
    : null;

export function Item(props: {
  depth: number;
  current: boolean;
  mark: ComponentChildren;
  name: string;
  count?: number;
  after?: ComponentChildren;
  menu?: ComponentChildren;
  onOpen: () => void;
  expanded?: boolean;
  target?: boolean;
}) {
  return (
    <div class={`side-line ${props.target ? 'target' : ''}`}>
      <button
        type="button"
        class="side-item"
        style={{ paddingLeft: 12 + props.depth * 16 }}
        aria-current={props.current ? 'page' : undefined}
        aria-expanded={props.expanded}
        onClick={props.onOpen}
      >
        <span class="side-mark" aria-hidden="true">
          {props.mark}
        </span>
        <span class="side-name">{props.name}</span>
        {props.after}
        {props.count ? <span class="count">{props.count}</span> : null}
      </button>
      {props.menu}
    </div>
  );
}

interface Landing {
  /** In which folder, or none. */
  folderId: string | null;
  beforeId: string | null;
}

/** Where what is dragged would go, from what it is between. Folders are drawn
 * ahead of the lists beside them, so each is ordered among its own kind. */
function landing(id: string, drop: Drop, side: Sidebar): Landing | null {
  const [kind] = id.split(':');
  const own = id.slice(kind.length + 1);
  const at = (item: string) => {
    const [type] = item.split(':');
    const its = item.slice(type.length + 1);
    return type === 'folder'
      ? { type, id: its, folderId: side.folders.find((one) => one.id === its)?.parentId ?? null }
      : { type, id: its, folderId: side.lists.find((one) => one.id === its)?.folderId ?? null };
  };
  if (drop.onto?.startsWith('folder:')) return { folderId: drop.onto.slice(7), beforeId: null };
  if (!drop.before) return { folderId: null, beforeId: null };
  const next = at(drop.before);
  if (next.type === kind) return { folderId: next.folderId, beforeId: next.id };
  if (kind === 'list') {
    const first = side.lists.find(
      (list) => list.folderId === next.folderId && !list.inbox && list.id !== own,
    );
    return { folderId: next.folderId, beforeId: first?.id ?? null };
  }
  return { folderId: next.folderId, beforeId: null };
}

export function ListTree(props: {
  side: Sidebar;
  place: Place;
  onVisit: (place: Place) => void;
}) {
  const { side, place } = props;
  const [shut, setShut] = usePreference<string[]>('shutFolders', []);
  const [adding, setAdding] = useState<HTMLElement | null>(null);
  const taskOver = useTaskOver();
  const scope = place.at === 'scope' ? place.scope : null;
  // A list opens as it was last looked at here: the board stays a board.
  const view = place.at === 'scope' ? place.view : 'outline';
  const ordered = side.lists.filter((list) => !list.inbox);

  const drag = useDrag(
    (id, drop) => {
      const [kind] = id.split(':');
      const own = id.slice(kind.length + 1);
      if (kind === 'priority') {
        const left = side.priorities.filter((one) => one !== own);
        const at = drop.before ? left.indexOf(drop.before.slice(9)) : left.length;
        void edit('list.prioritise', { id: own, position: at + 1 });
      } else if (kind === 'filter') {
        const left = side.filters.filter((one) => one.id !== own);
        const at = left.findIndex((one) => `filter:${one.id}` === drop.before);
        void edit('filter.move', { id: own, index: at < 0 ? left.length : at });
      } else {
        const to = landing(id, drop, side);
        if (to) void edit(`${kind}.place`, { id: own, ...to });
      }
    },
    (id, drop) => {
      const [kind] = id.split(':');
      return drop.zone === (kind === 'priority' ? 'priorities' : kind === 'filter' ? 'filters' : 'lists');
    },
  );
  const into = drag.drop?.onto?.startsWith('folder:') ? drag.drop.onto : null;
  const line = (id: string) => (!into && drag.drop?.before === id ? 'drop-above' : undefined);

  const newList = (folderId: string | null) =>
    askName('New list', 'Add', async (name) => {
      const id = await edit<string>('list.add', { name, folderId });
      if (id) {
        props.onVisit({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: id } });
      }
    });

  const listItem = (list: ListItem, depth: number) => (
    <Item
      depth={depth}
      current={scope?.kind === 'list' && scope.listId === list.id && !scope.entered}
      mark={<ListMark id={list.id} color={list.color} inbox={list.inbox} />}
      name={list.name}
      count={list.open}
      target={taskOver === list.id}
      after={list.shared ? <Users size={14} aria-label="Shared" /> : null}
      onOpen={() => props.onVisit({ at: 'scope', view, scope: { kind: 'list', listId: list.id } })}
      menu={<RowMenu name={list.name} items={listItems(list, side, place)} />}
    />
  );
  const nestedItem = (item: NestedItem, depth: number) => (
    <Item
      key={item.id}
      depth={depth}
      current={scope?.kind === 'list' && scope.entered === item.id}
      mark={
        <ListMark
          id={item.id}
          color={side.lists.find((list) => list.id === item.listId)?.color ?? null}
        />
      }
      name={item.name}
      count={item.open}
      onOpen={() =>
        props.onVisit({
          at: 'scope',
          view,
          scope: { kind: 'list', listId: item.listId, entered: item.id },
        })
      }
      menu={<RowMenu name={item.name} items={nestedItems(item, place)} />}
    />
  );
  const withNested = (list: ListItem, depth: number) => (
    <div key={list.id}>
      <div
        class={line(`list:${list.id}`)}
        {...(list.inbox ? { 'data-drag-item': `list:${list.id}` } : drag.item(`list:${list.id}`, list.name))}
      >
        {listItem(list, depth)}
      </div>
      {side.nested
        .filter((item) => item.listId === list.id)
        .map((item) => nestedItem(item, depth + 1 + item.depth))}
    </div>
  );
  const inside = (folderId: string | null, depth: number): ComponentChildren => [
    ...side.folders
      .filter((folder) => folder.parentId === folderId)
      .map((folder) => {
        const open = !shut.includes(folder.id);
        return (
          <div key={folder.id}>
            <div class={line(`folder:${folder.id}`)} {...drag.item(`folder:${folder.id}`, folder.name)}>
              <Item
                depth={depth}
                current={false}
                expanded={open}
                target={into === `folder:${folder.id}`}
                mark={open ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
                name={folder.name}
                onOpen={() =>
                  setShut(open ? [...shut, folder.id] : shut.filter((id) => id !== folder.id))
                }
                menu={<FolderMenu folder={folder} side={side} onList={newList} />}
              />
            </div>
            {open ? inside(folder.id, depth + 1) : null}
          </div>
        );
      }),
    ...ordered
      .filter((list) => list.folderId === folderId)
      .map((list) => withNested(list, depth)),
  ];
  const inbox = side.lists.find((list) => list.inbox);
  const pinned = side.nested.filter((item) => item.pinned);
  const priorities = side.priorities.flatMap((id) => side.lists.filter((list) => list.id === id));
  return (
    <>
      {inbox ? (
        // A zone too, so a task can be dropped on the Inbox.
        <div {...drag.zone('lists')}>{withNested(inbox, 0)}</div>
      ) : null}
      {pinned.map((item) => nestedItem(item, 0))}
      <div {...drag.zone('filters')}>
        {side.filters.map((filter) => (
          <div
            key={filter.id}
            class={line(`filter:${filter.id}`)}
            {...drag.item(`filter:${filter.id}`, filter.name)}
          >
            <Item
              depth={0}
              current={scope?.kind === 'filter' && scope.id === filter.id}
              mark={<Filter size={16} />}
              name={filter.name}
              onOpen={() =>
                props.onVisit({
                  at: 'scope',
                  view: 'outline',
                  scope: { kind: 'filter', id: filter.id },
                })
              }
              menu={<RowMenu name={filter.name} items={filterItems(filter, side, place)} />}
            />
          </div>
        ))}
      </div>
      {priorities.length ? (
        <>
          <div class="side-head">
            <h2>Priorities</h2>
          </div>
          <div {...drag.zone('priorities')}>
            {priorities.map((list) => (
              <div
                key={list.id}
                class={line(`priority:${list.id}`)}
                {...drag.item(`priority:${list.id}`, list.name)}
              >
                {listItem(list, 0)}
              </div>
            ))}
          </div>
        </>
      ) : null}
      <div class="side-head">
        <h2>Lists</h2>
        <IconButton
          icon={Plus}
          label="New list or folder"
          expanded={adding !== null}
          onClick={(event) => setAdding(event.currentTarget as HTMLElement)}
        />
      </div>
      <div class="side-lists" {...drag.zone('lists')}>
        {inside(null, 0)}
        {ordered.length === 0 && side.folders.length === 0 ? (
          <p class="quiet side-none">No lists yet</p>
        ) : null}
      </div>
      {side.shelved ? (
        <Item
          depth={0}
          current={false}
          mark={<Archive size={16} />}
          name="Lists put away"
          count={side.shelved}
          onOpen={openShelf}
        />
      ) : null}
      {drag.ghost}
      {adding ? (
        <Menu
          anchor={adding}
          label="New"
          onClose={() => setAdding(null)}
          items={[
            { label: 'New list', onPick: () => newList(null) },
            {
              label: 'New folder',
              onPick: () =>
                askName(
                  'New folder',
                  'Add',
                  (name) => void edit('folder.add', { name, folderId: null }),
                ),
            },
            { label: 'New filter', onPick: () => void openRules({}) },
            { label: 'Join a shared list', apart: true, onPick: () => openJoin() },
          ]}
        />
      ) : null}
    </>
  );
}
