// The account: how sync is, its devices, its password, and leaving.

import { LogOut, RefreshCw } from 'lucide-preact';
import { useEffect, useId, useState } from 'preact/hooks';
import { call, useStatus, useView } from '../client';
import { ownServer, server } from '../server';
import { edit, say } from './actions';
import { asked } from './asking';
import { openPane, Pane } from './panes';
import { Group, Setting } from './settings-parts';
import { signOut, syncText } from './sidebar';

interface Account {
  email: string | null;
  devices: {
    id: string;
    name: string | null;
    platform: string | null;
    createdAt: string;
    lastSeenAt: string | null;
    current: boolean;
  }[];
  subscription: {
    required: boolean;
    active: boolean;
    entitled: boolean;
    expiresAt: string | null;
    comp: boolean;
  };
}

/** `just now`, `3 hours ago`, or the day, once it is further back. */
function since(at: number): string {
  const minutes = Math.round((Date.now() - at) / 60_000);
  if (minutes < 2) return 'just now';
  if (minutes < 60) return `${minutes} minutes ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return hours === 1 ? 'an hour ago' : `${hours} hours ago`;
  return new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' });
}

export function AccountPage() {
  const { status } = useStatus();
  const { data: synced } = useView<{ lastSyncedAtMs: number | null }>('view.diagnostics');
  const [account, setAccount] = useState<Account | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const read = () =>
    call<Account>('account.get').then(
      (now) => {
        setAccount(now);
        setProblem(null);
      },
      (error: Error) => setProblem(error.message),
    );
  useEffect(() => void read(), []);
  const bought = account?.subscription;
  return (
    <>
      <Group>
        <Setting label="Signed in as">
          <span class="setting-value">{status.email}</span>
        </Setting>
        {ownServer() ? (
          <Setting label="Your own server">
            <span class="setting-value">{new URL(server().sync).host}</span>
          </Setting>
        ) : null}
        <Setting label="Last synced">
          <span class="setting-value">
            {syncText(status) ?? (synced?.lastSyncedAtMs ? since(synced.lastSyncedAtMs) : 'Not yet')}
          </span>
        </Setting>
        {bought?.required || bought?.entitled ? (
          <Setting label="Takt Sync">
            <span class="setting-value">
              {!bought.active
                ? 'Not bought. Buy it in Takt on a phone.'
                : bought.comp
                  ? 'Given to you'
                  : bought.expiresAt
                    ? `Until ${new Date(bought.expiresAt).toLocaleDateString('en-GB', { dateStyle: 'long' })}`
                    : 'On'}
            </span>
          </Setting>
        ) : null}
        <div class="together">
          <button
            type="button"
            class="button"
            onClick={() => void call('sync').then(() => say({ text: 'Synced' }))}
          >
            <RefreshCw size={16} aria-hidden="true" /> Sync now
          </button>
          <button type="button" class="button" onClick={() => void signOut()}>
            <LogOut size={16} aria-hidden="true" /> Sign out
          </button>
        </div>
      </Group>
      <Group title="Devices">
        {problem ? (
          <div class="setting">
            <span class="problem">{problem}</span>
            <button type="button" class="button small" onClick={() => void read()}>
              Try again
            </button>
          </div>
        ) : null}
        <ul class="people">
          {account?.devices.map((device) => (
            <li key={device.id}>
              <span>{device.name ?? device.platform ?? 'A device'}</span>
              <span class="quiet">
                {device.current
                  ? 'This browser'
                  : device.lastSeenAt
                    ? since(Date.parse(device.lastSeenAt))
                    : 'Not seen yet'}
              </span>
            </li>
          ))}
        </ul>
      </Group>
      <Group title="Password and account">
        <div class="together">
          <button
            type="button"
            class="button"
            onClick={() => openPane((close) => <ChangePassword onClose={close} />)}
          >
            Change password
          </button>
          <button
            type="button"
            class="button danger"
            onClick={async () => {
              const sure = await asked({
                title: 'Delete your account?',
                text: 'Your tasks go from Takt’s server and from this browser. A list you share passes to someone still in it. Your other devices keep their own copies. This can’t be undone.',
                confirm: 'Delete account',
              });
              if (sure) await edit('account.delete');
            }}
          >
            Delete account
          </button>
        </div>
      </Group>
    </>
  );
}

const SHORTEST = 6;

function ChangePassword(props: { onClose: () => void }) {
  const id = useId();
  const [password, setPassword] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <Pane title="Change password" onClose={props.onClose}>
      <form
        class="stack"
        onSubmit={async (event) => {
          event.preventDefault();
          setBusy(true);
          const changed = await edit<null>('auth.setPassword', { password }, setProblem);
          setBusy(false);
          if (changed === undefined) return;
          props.onClose();
          say({ text: 'Password changed' });
        }}
      >
        <label for={id}>New password</label>
        <input
          id={id}
          type="password"
          class="field"
          autocomplete="new-password"
          autoFocus
          value={password}
          onInput={(event) => {
            setPassword(event.currentTarget.value);
            setProblem(null);
          }}
        />
        {problem ? (
          <p class="problem" role="alert">
            {problem}
          </p>
        ) : null}
        <div class="buttons">
          <button type="button" class="button" onClick={props.onClose}>
            Cancel
          </button>
          <button type="submit" class="button primary" disabled={busy || password.length < SHORTEST}>
            Change
          </button>
        </div>
      </form>
    </Pane>
  );
}
