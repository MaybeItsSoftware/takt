// A shared list: inviting, joining, who is in it, leaving and stopping.

import { Copy, UserPlus, UserMinus } from 'lucide-preact';
import { useEffect, useId, useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { edit, say } from './actions';
import { askFirst, openPane, Pane } from './panes';
import { IconButton } from './parts';
import { go } from './router';

interface Sharing {
  owner: boolean;
  members: { accountId: string; email: string | null; owner: boolean; you: boolean }[];
}

interface Shared {
  id: string;
  name: string;
}

export const openSharing = (list: Shared) =>
  openPane((close) => <SharingPane list={list} onClose={close} />);

/** Leaving and stopping can't be undone from here, so both ask. */
export function askToLeave(list: Shared): void {
  askFirst(
    `Leave “${list.name}”?`,
    'It goes from your devices. The others keep it.',
    'Leave the list',
    async () => {
      if ((await edit('share.leave', { id: list.id })) === undefined) return;
      go({ at: 'today' });
      say({ text: `Left ${list.name}` });
    },
  );
}

export function askToStop(list: Shared): void {
  askFirst(
    `Stop sharing “${list.name}”?`,
    'It stays yours and goes from everyone else’s devices.',
    'Stop sharing',
    async () => {
      if ((await edit('share.stop', { id: list.id })) === undefined) return;
      say({ text: `${list.name} isn’t shared any more` });
    },
  );
}

function SharingPane(props: { list: Shared; onClose: () => void }) {
  const { list } = props;
  const { data, loaded } = useView<Sharing | null>('view.sharing', { id: list.id });
  const [invite, setInvite] = useState<{ link: string; code: string } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async (method: string, args: unknown) => {
    setBusy(true);
    setProblem(null);
    const answer = await edit<{ link: string; code: string }>(method, args, setProblem);
    setBusy(false);
    return answer;
  };
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      say({ text: 'Copied' });
    } catch {
      setProblem('The browser didn’t allow copying. Select the link instead.');
    }
  };
  if (!loaded) return null;
  const owner = data?.owner ?? true;
  return (
    <Pane
      title={data ? `People in “${list.name}”` : `Share “${list.name}”`}
      onClose={props.onClose}
      foot={
        data ? (
          <button
            type="button"
            class="button danger"
            onClick={() => (owner ? askToStop(list) : askToLeave(list))}
          >
            {owner ? 'Stop sharing' : 'Leave the list'}
          </button>
        ) : null
      }
    >
      {data ? (
        <ul class="people">
          {data.members.map((member) => (
            <li key={member.accountId}>
              <span>{member.you ? 'You' : (member.email ?? 'Someone')}</span>
              {member.owner ? <span class="quiet">Owner</span> : null}
              {owner && !member.you ? (
                <IconButton
                  icon={UserMinus}
                  label={`Remove ${member.email ?? 'them'}`}
                  disabled={busy}
                  onClick={() =>
                    void run('share.remove', { id: list.id, accountId: member.accountId })
                  }
                />
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {invite ? (
        <div class="stack">
          <div class="together">
            <input
              type="text"
              class="field mono"
              readOnly
              aria-label="Invite link"
              value={invite.link}
              onFocus={(event) => event.currentTarget.select()}
            />
            <button type="button" class="button" onClick={() => void copy(invite.link)}>
              <Copy size={16} aria-hidden="true" /> Copy
            </button>
          </div>
          <p class="quiet">
            For one person, within seven days. The code is <span class="mono">{invite.code}</span>.
          </p>
        </div>
      ) : null}
      {owner ? (
        <button
          type="button"
          class={`button ${invite ? '' : 'primary'}`}
          disabled={busy}
          onClick={async () => {
            const made = await run('share.invite', { id: list.id });
            if (made) setInvite(made);
          }}
        >
          <UserPlus size={16} aria-hidden="true" />
          {invite ? 'Invite someone else' : 'Make an invite link'}
        </button>
      ) : null}
      {problem ? (
        <p class="problem" role="alert">
          {problem}
        </p>
      ) : null}
    </Pane>
  );
}

export const openJoin = (code = '') => openPane((close) => <Join code={code} onClose={close} />);

function Join(props: { code: string; onClose: () => void }) {
  const box = useRef<HTMLDialogElement>(null);
  const id = useId();
  const [text, setText] = useState(props.code);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => box.current?.showModal(), []);
  const join = async () => {
    setBusy(true);
    setProblem(null);
    const joined = await edit<{ name: string; listId: string; joined: boolean }>(
      'share.join',
      { text },
      setProblem,
    );
    setBusy(false);
    if (!joined) return;
    box.current?.close();
    say({ text: joined.joined ? `You’re already in ${joined.name}` : `Joined ${joined.name}` });
    go({ at: 'scope', view: 'outline', scope: { kind: 'list', listId: joined.listId } });
  };
  return (
    <dialog ref={box} class="ask" onClose={props.onClose} aria-label="Join a shared list">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void join();
        }}
      >
        <h2>Join a shared list</h2>
        <label for={id}>Invite link or code</label>
        <input
          id={id}
          type="text"
          class="field"
          autoFocus
          value={text}
          onInput={(event) => setText(event.currentTarget.value)}
        />
        {problem ? (
          <p class="problem" role="alert">
            {problem}
          </p>
        ) : null}
        <div class="buttons">
          <button type="button" class="button" onClick={() => box.current?.close()}>
            Cancel
          </button>
          <button type="submit" class="button primary" disabled={busy || !text.trim()}>
            Join
          </button>
        </div>
      </form>
    </dialog>
  );
}
