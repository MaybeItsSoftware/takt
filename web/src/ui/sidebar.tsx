// The lists, in their folders, and the account.

import {
  ChartNoAxesColumn,
  CircleUser,
  History,
  Layers,
  LogOut,
  RefreshCw,
  Search,
  Settings,
  Sun,
  Timer,
} from 'lucide-preact';
import { useState } from 'preact/hooks';
import { call, useView } from '../client';
import type { Status } from '../shared';
import type { Sidebar as Lists } from '../types';
import { say } from './actions';
import { Item, ListTree } from './listtree';
import { Ask, Menu } from './parts';
import { show } from './overlays';
import { go, type Place } from './router';

export function Sidebar(props: { place: Place; status: Status; onGo: () => void }) {
  const { data } = useView<Lists>('view.sidebar');
  const { place } = props;
  const scope = place.at === 'scope' ? place.scope : null;
  const visit = (to: Place) => {
    go(to);
    props.onGo();
  };
  const view = place.at === 'scope' ? place.view : 'outline';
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
        <Item
          depth={0}
          current={scope?.kind === 'everything'}
          mark={<Layers size={16} />}
          name="Everything"
          onOpen={() => visit({ at: 'scope', view, scope: { kind: 'everything' } })}
        />
        {data ? <ListTree side={data} place={place} onVisit={visit} /> : null}
      </div>
      <Account status={props.status} place={place} onVisit={visit} />
    </nav>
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
            { label: 'History', icon: History, onPick: () => show({ kind: 'history' }) },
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
