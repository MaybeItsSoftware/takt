// Deleting, history, and taking everything out.

import { Download, History } from 'lucide-preact';
import { toDay } from '../format';
import { edit } from './actions';
import { download } from './files';
import { show } from './overlays';
import { Switch } from './parts';
import { usePreference } from './preferences';
import { Group } from './settings-parts';

const FORMATS = {
  markdown: { label: 'Markdown', extension: 'md', type: 'text/markdown' },
  json: { label: 'JSON', extension: 'json', type: 'application/json' },
} as const;

export function GeneralPage() {
  const [ask, setAsk] = usePreference('askToDelete', false);
  const save = async (format: keyof typeof FORMATS) => {
    const text = await edit<string>('view.export', { format });
    if (text === undefined) return;
    const { extension, type } = FORMATS[format];
    download(`Takt ${toDay(new Date())}.${extension}`, text, type);
  };
  return (
    <>
      <Group>
        <Switch label="Ask before deleting a task" on={ask} onChange={setAsk} />
        <button type="button" class="button" onClick={() => show({ kind: 'history' })}>
          <History size={16} aria-hidden="true" /> Go back in history
        </button>
      </Group>
      <Group title="Export everything">
        <div class="together">
          {(Object.keys(FORMATS) as (keyof typeof FORMATS)[]).map((format) => (
            <button key={format} type="button" class="button" onClick={() => void save(format)}>
              <Download size={16} aria-hidden="true" /> {FORMATS[format].label}
            </button>
          ))}
        </div>
      </Group>
    </>
  );
}
