// The lists, in their folders, and the account.

import {
  Archive,
  ChartNoAxesColumn,
  ChevronDown,
  ChevronRight,
  CircleUser,
  EllipsisVertical,
  Filter,
  Inbox,
  Layers,
  LogOut,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Sun,
  Timer,
  Users,
} from 'lucide-preact';
import type { ComponentChildren } from 'preact';
import { useState } from 'preact/hooks';
import { call, useView } from '../client';
import type { Status } from '../shared';
import type { ListItem, Sidebar as Lists } from '../types';
import { edit, say, undo } from './actions';
import { Ask, Dot, IconButton, Menu, NameDialog } from './parts';
import { usePreference } from './preferences';
import { go, type Place } from './router';

type Naming =
  | { kind: 'list'; folderId: string | null }
  | { kind: 'folder' }
  | { kind: 'rename'; list: ListItem };

export function Sidebar(props: { place: Place; status: Status; onGo: () => void }) {
  const { data } = useView<Lists>('view.sidebar');
  const [shut, setShut] = usePreference<string[]>('shutFolders', []);
  const [adding, setAdding] = useState<HTMLElement | null>(null);
  const [naming, setNaming] = useState<Naming | null>(null);
  const { place } = props;
  const scope = place.at === 'scope' ? place.scope : null;
  const visit = (to: Place) => {
    go(to);
    props.onGo();
  };
  // A list opens as it was last looked at here: the board stays a board.
  const view = place.at === 'scope' ? place.view : 'outline';
  const lists = data?.lists ?? [];
  const inbox = lists.find((list) => list.inbox);

  const listItem = (list: ListItem, depth: number) => (
    <div key={list.id}>
      <Item
        depth={depth}
        current={scope?.kind === 'list' && scope.listId === list.id && !scope.entered}
        mark={list.inbox ? <Inbox size={16} /> : <Dot color={list.color} />}
        name={list.name}
        count={list.open}
        after={list.shared ? <Users size={14} aria-label="Shared" /> : null}
        onOpen={() => visit({ at: 'scope', view, scope: { kind: 'list', listId: list.id } })}
        menu={list.inbox ? null : <ListMenu list={list} onRename={() => setNaming({ kind: 'rename', list })} place={place} />}
      />
      {(data?.nested ?? [])
        .filter((item) => item.listId === list.id)
        .map((item) => (
          <Item
            key={item.id}
            depth={depth + 1 + item.depth}
            current={scope?.kind === 'list' && scope.entered === item.id}
            mark={<Dot color={list.color} />}
            name={item.name}
            count={item.open}
            onOpen={() =>
              visit({
                at: 'scope',
                view,
                scope: { kind: 'list', listId: list.id, entered: item.id },
              })
            }
          />
        ))}
    </div>
  );

  const inside = (folderId: string | null, depth: number): ComponentChildren => [
    ...(data?.folders ?? [])
      .filter((folder) => folder.parentId === folderId)
      .map((folder) => {
        const open = !shut.includes(folder.id);
        return (
          <div key={folder.id}>
            <button
              type="button"
              class="side-item"
              style={{ paddingLeft: 12 + depth * 16 }}
              aria-expanded={open}
              onClick={() =>
                setShut(open ? [...shut, folder.id] : shut.filter((id) => id !== folder.id))
              }
            >
              {open ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
              <span class="side-name">{folder.name}</span>
            </button>
            {open ? inside(folder.id, depth + 1) : null}
          </div>
        );
      }),
    ...lists
      .filter((list) => list.folderId === folderId && !list.inbox)
      .map((list) => listItem(list, depth)),
  ];

  return (
    <nav class="sidebar" aria-label="Lists">
      <div class="side-scroll">
        <Item
          depth={0}
          current={place.at === 'search'}
          mark={<Search size={16} />}
          name="Search"
          onOpen={() => visit({ at: 'search' })}
        />
        <Item
          depth={0}
          current={place.at === 'today'}
          mark={<Sun size={16} />}
          name="Today"
          onOpen={() => visit({ at: 'today' })}
        />
        <Item
          depth={0}
          current={place.at === 'focus'}
          mark={<Timer size={16} />}
          name="Focus"
          onOpen={() => visit({ at: 'focus' })}
        />
        <Item
          depth={0}
          current={place.at === 'review'}
          mark={<ChartNoAxesColumn size={16} />}
          name="Review"
          onOpen={() => visit({ at: 'review' })}
        />
        {inbox ? listItem(inbox, 0) : null}
        <Item
          depth={0}
          current={scope?.kind === 'everything'}
          mark={<Layers size={16} />}
          name="Everything"
          onOpen={() => visit({ at: 'scope', view, scope: { kind: 'everything' } })}
        />
        {(data?.filters ?? []).map((filter) => (
          <Item
            key={filter.id}
            depth={0}
            current={scope?.kind === 'filter' && scope.id === filter.id}
            mark={<Filter size={16} />}
            name={filter.name}
            onOpen={() =>
              visit({ at: 'scope', view: 'outline', scope: { kind: 'filter', id: filter.id } })
            }
          />
        ))}
        <div class="side-head">
          <h2>Lists</h2>
          <IconButton
            icon={Plus}
            label="New list or folder"
            expanded={adding !== null}
            onClick={(event) => setAdding(event.currentTarget as HTMLElement)}
          />
        </div>
        {inside(null, 0)}
        {data && lists.length <= 1 && data.folders.length === 0 ? (
          <p class="quiet side-none">No lists yet</p>
        ) : null}
      </div>
      <Account status={props.status} place={place} onVisit={visit} />
      {adding ? (
        <Menu
          anchor={adding}
          label="New"
          onClose={() => setAdding(null)}
          items={[
            { label: 'New list', onPick: () => setNaming({ kind: 'list', folderId: null }) },
            { label: 'New folder', onPick: () => setNaming({ kind: 'folder' }) },
          ]}
        />
      ) : null}
      {naming ? (
        <NameDialog
          title={
            naming.kind === 'rename'
              ? 'Rename list'
              : naming.kind === 'folder'
                ? 'New folder'
                : 'New list'
          }
          action={naming.kind === 'rename' ? 'Rename' : 'Add'}
          value={naming.kind === 'rename' ? naming.list.name : ''}
          onClose={() => setNaming(null)}
          onName={async (name) => {
            if (naming.kind === 'rename') {
              const { id, color } = naming.list;
              await edit('list.edit', { id, name, color });
            } else if (naming.kind === 'folder') {
              await edit('folder.add', { name, folderId: null });
            } else {
              const id = await edit<string>('list.add', { name, folderId: naming.folderId });
              if (id) visit({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: id } });
            }
          }}
        />
      ) : null}
    </nav>
  );
}

function Item(props: {
  depth: number;
  current: boolean;
  mark: ComponentChildren;
  name: string;
  count?: number;
  after?: ComponentChildren;
  menu?: ComponentChildren;
  onOpen: () => void;
}) {
  return (
    <div class="side-line">
      <button
        type="button"
        class="side-item"
        style={{ paddingLeft: 12 + props.depth * 16 }}
        aria-current={props.current ? 'page' : undefined}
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

function ListMenu(props: { list: ListItem; place: Place; onRename: () => void }) {
  const { list, place } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  return (
    <>
      <IconButton
        icon={EllipsisVertical}
        label={`Options for ${list.name}`}
        class="side-menu"
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor ? (
        <Menu
          anchor={anchor}
          label={`Options for ${list.name}`}
          onClose={() => setAnchor(null)}
          items={[
            { label: 'Rename', icon: Pencil, onPick: props.onRename },
            {
              label: 'Archive',
              icon: Archive,
              onPick: async () => {
                if ((await edit('list.archive', { id: list.id })) === undefined) return;
                if (
                  place.at === 'scope' &&
                  place.scope.kind === 'list' &&
                  place.scope.listId === list.id
                ) {
                  go({ at: 'today' });
                }
                say({ text: `Archived ${list.name}`, undo: () => void undo() });
              },
            },
          ]}
        />
      ) : null}
    </>
  );
}

/** What sync has to say, only when there is something to know. */
export function syncText(status: Status): string | null {
  switch (status.phase) {
    case 'offline':
      return status.unsent ? 'Offline. Changes are kept here.' : 'Offline';
    case 'failed':
    case 'needsSubscription':
      return status.problem;
    default:
      return status.lasting
        ? null
        : 'This browser won’t keep your tasks after you close the tab.';
  }
}

function Account(props: { status: Status; place: Place; onVisit: (to: Place) => void }) {
  const { status } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const [asking, setAsking] = useState(false);
  const text = syncText(status);
  const signOut = async (losing: boolean) => {
    try {
      await call('auth.signOut', { losing });
    } catch (error) {
      if ((error as { code?: string }).code === 'unsent') setAsking(true);
      else say({ text: (error as Error).message, problem: true });
    }
  };
  return (
    <div class="account">
      {text ? (
        <p class="sync-text" role="status">
          {text}
        </p>
      ) : null}
      <Item
        depth={0}
        current={props.place.at === 'settings'}
        mark={<Settings size={16} />}
        name="Settings"
        onOpen={() => props.onVisit({ at: 'settings' })}
      />
      <button
        type="button"
        class="side-item"
        aria-haspopup="menu"
        aria-expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget)}
      >
        <span class="side-mark" aria-hidden="true">
          <CircleUser size={16} />
        </span>
        <span class="side-name">{status.email ?? 'Account'}</span>
      </button>
      {anchor ? (
        <Menu
          anchor={anchor}
          label="Account"
          onClose={() => setAnchor(null)}
          items={[
            { label: 'Sync now', icon: RefreshCw, onPick: () => void call('sync') },
            { label: 'Sign out', icon: LogOut, onPick: () => void signOut(false) },
          ]}
        />
      ) : null}
      {asking ? (
        <Ask
          title="Sign out and lose changes?"
          text="Some changes made here haven’t reached your account. Signing out now deletes them."
          confirm="Sign out anyway"
          onConfirm={() => void signOut(true)}
          onClose={() => setAsking(false)}
        />
      ) : null}
    </div>
  );
}
