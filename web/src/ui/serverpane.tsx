// Syncing with a server of one's own rather than Takt's.

import { useId, useState } from 'preact/hooks';
import { chooseServer, ownServer, readServer } from '../server';
import { Pane } from './panes';

export function ServerPane(props: { onClose: () => void }) {
  const own = ownServer();
  const id = useId();
  const [typed, setTyped] = useState({
    sync: own?.sync ?? '',
    auth: own?.auth ?? '',
    key: own?.key ?? '',
  });
  const [problem, setProblem] = useState<string | null>(null);
  const field = (name: keyof typeof typed, label: string, placeholder: string) => (
    <div class="server-field">
      <label for={`${id}-${name}`}>{label}</label>
      <input
        id={`${id}-${name}`}
        type="text"
        class="field"
        inputMode={name === 'key' ? undefined : 'url'}
        autocapitalize="off"
        spellcheck={false}
        placeholder={placeholder}
        value={typed[name]}
        onInput={(event) => {
          setTyped({ ...typed, [name]: event.currentTarget.value });
          setProblem(null);
        }}
      />
    </div>
  );
  return (
    <Pane
      title="Your own server"
      onClose={props.onClose}
      foot={
        <>
          {own ? (
            <button type="button" class="button" onClick={() => chooseServer(null)}>
              Use Takt’s server
            </button>
          ) : null}
          <button
            type="button"
            class="button primary"
            onClick={() => {
              const read = readServer(typed);
              if ('problem' in read) setProblem(read.problem);
              else chooseServer(read);
            }}
          >
            Use this server
          </button>
        </>
      }
    >
      {field('sync', 'Sync server', 'https://takt.example.com')}
      {field('auth', 'Sign-in server', 'https://auth.example.com')}
      {field('key', 'Publishable key, for Supabase', 'sb_publishable_…')}
      <p class="quiet">
        The sync server has to allow this page: add {location.origin} to its WEB_APP_ORIGINS.
      </p>
      {problem ? (
        <p class="problem" role="alert">
          {problem}
        </p>
      ) : null}
    </Pane>
  );
}
