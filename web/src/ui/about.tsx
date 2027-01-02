// Which Takt this is, what it is made with, and what to send when something
// is wrong.

import { Copy } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useStatus, useView } from '../client';
import { say } from './actions';
import { openPane, Pane } from './panes';
import { Group } from './settings-parts';

declare const __BUILT_AT__: number;

const text = (from: () => Promise<{ default: string }>) => () => from().then((one) => one.default);

/** Fetched when one is opened. */
const LICENCES: [string, () => Promise<string>][] = [
  ['Takt', text(() => import('../../../LICENSE?raw'))],
  ['IBM Plex Sans', text(() => import('../../../shared/fonts/IBMPlexSans-OFL.txt?raw'))],
  ['Lilex', text(() => import('../../../shared/fonts/Lilex-OFL.txt?raw'))],
  ['Inter', text(() => import('../../../shared/fonts/Inter-OFL.txt?raw'))],
  ['Geist and Geist Mono', text(() => import('../../../shared/fonts/Geist-OFL.txt?raw'))],
  ['Arvo', text(() => import('../../../shared/fonts/Arvo-OFL.txt?raw'))],
  ['JetBrains Mono', text(() => import('../../../shared/fonts/JetBrainsMono-OFL.txt?raw'))],
  ['Lucide icons', text(() => import('../../node_modules/lucide-preact/LICENSE?raw'))],
  ['Preact', text(() => import('../../node_modules/preact/LICENSE?raw'))],
  ['micromark', text(() => import('../../node_modules/micromark/license?raw'))],
  [
    'browser_wasi_shim',
    text(() => import('../../node_modules/@bjorn3/browser_wasi_shim/LICENSE-MIT?raw')),
  ],
];

export function AboutPage() {
  return (
    <>
      <Group>
        <p>
          Takt for the web, built{' '}
          {new Date(__BUILT_AT__).toLocaleDateString('en-GB', { dateStyle: 'long' })}
        </p>
      </Group>
      <Diagnostics />
      <Group title="Licences">
        {LICENCES.map(([name, read]) => (
          <div key={name} class="setting">
            <span>{name}</span>
            <button
              type="button"
              class="button small"
              aria-label={`Read the licence for ${name}`}
              onClick={async () => {
                const words = await read();
                openPane((close) => (
                  <Pane title={name} onClose={close}>
                    <pre class="licence">{words}</pre>
                  </Pane>
                ));
              }}
            >
              Read
            </button>
          </div>
        ))}
      </Group>
    </>
  );
}

const NAMES: Record<string, string> = {
  zone: 'Time zone',
  lists: 'Lists',
  archivedLists: 'Lists put away',
  folders: 'Folders',
  filters: 'Filters',
  conditions: 'Conditions',
  dailies: 'Dailies',
  themes: 'Themes of your own',
  deviceId: 'This device',
  cursor: 'Read up to',
  lastSyncedAtMs: 'Last synced',
  unsentSeq: 'Waiting to be sent',
};

/** Counts and sync's state, with nothing anyone has written. */
function Diagnostics() {
  const { data } = useView<Record<string, string | number | null>>('view.diagnostics');
  const { status } = useStatus();
  const [open, setOpen] = useState(false);
  if (!data) return null;
  const lines = [
    ['Sync', status.problem ? `${status.phase}: ${status.problem}` : status.phase],
    ...Object.entries(NAMES).map(([key, name]) => {
      const value = data[key];
      if (key === 'lastSyncedAtMs') {
        return [name, value ? new Date(value as number).toLocaleString('en-GB') : 'Never'];
      }
      if (key === 'unsentSeq') return [name, value === null ? 'Nothing' : 'Some changes'];
      return [name, String(value ?? 'None')];
    }),
    ['Browser', navigator.userAgent],
  ];
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(lines.map((line) => line.join(': ')).join('\n'));
      say({ text: 'Copied' });
    } catch {
      say({ text: 'The browser didn’t allow copying.', problem: true });
    }
  };
  return (
    <Group title="Diagnostics">
      <div class="together">
        <button type="button" class="button" aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? 'Hide' : 'Show'}
        </button>
        <button type="button" class="button" onClick={() => void copy()}>
          <Copy size={16} aria-hidden="true" /> Copy
        </button>
      </div>
      {open ? (
        <dl class="diagnostics">
          {lines.map(([name, value]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd class="mono">{value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
    </Group>
  );
}
