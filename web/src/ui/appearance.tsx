// How Takt looks: the theme, which every device shares unless this browser
// has one of its own, and the faces, sizes and effects, which are its own.

import { Check, Download, Ellipsis, Trash2, Upload } from 'lucide-preact';
import { useRef, useState } from 'preact/hooks';
import { useView } from '../client';
import { edit, say } from './actions';
import { asked } from './asking';
import { CELEBRATIONS, chime, play, type Celebration } from './celebrate';
import { choose, download } from './files';
import { Dropdown, IconButton, Menu, Segments, Switch } from './parts';
import { usePreference } from './preferences';
import { Group, Setting } from './settings-parts';
import {
  FAMILIES,
  TEXT_SCALES,
  type Appearance,
  type Framing,
  type OwnChoice,
  type Typography,
} from './theme';

interface Theme {
  id: string;
  name: string;
  locked: 'light' | 'dark' | null;
  /** The page, a row, its words and the accent. */
  light: string[];
  dark: string[];
  /** The account's own, by its row. */
  row: string | null;
}

interface Themes {
  selected: string;
  appearance: Appearance;
  themes: Theme[];
  broken: { row: string; name: string; why: string | null }[];
}

const LARGEST = 1_000_000;

export function AppearancePage() {
  const { data } = useView<Themes>('view.themes');
  const [own, setOwn] = usePreference<OwnChoice | null>('ownTheme', null);
  if (!data) return null;
  const selected = own?.selected ?? data.selected;
  const appearance = own?.appearance ?? data.appearance;
  const pick = (change: OwnChoice) =>
    own ? setOwn({ ...own, ...change }) : void edit('theme.choose', change);
  const locked = data.themes.find((theme) => theme.id === selected)?.locked;
  const bring = async () => {
    for (const file of await choose('.json,application/json')) {
      if (file.size > LARGEST) {
        say({ text: `${file.name} is too large to be a theme.`, problem: true });
        continue;
      }
      const made = await edit<{ id: string; name: string; warnings: string[] }>('theme.import', {
        name: file.name,
        text: await file.text(),
      });
      if (!made) return;
      pick({ selected: made.id });
      say({
        text: made.warnings.length
          ? `Added ${made.name}. ${made.warnings[0]}`
          : `Added ${made.name}`,
      });
    }
  };
  return (
    <>
      <Group>
        <Setting label="Appearance">
          <Segments
            label="Appearance"
            value={locked ?? appearance}
            options={[
              { value: 'light', label: 'Light' },
              { value: 'dark', label: 'Dark' },
              { value: 'system', label: 'System' },
            ]}
            onChange={(value) => pick({ appearance: value as Appearance })}
          />
        </Setting>
        {locked ? <p class="quiet">This theme is only ever {locked}.</p> : null}
        <Switch
          label="Only in this browser"
          on={own !== null}
          onChange={(on) =>
            setOwn(on ? { selected: data.selected, appearance: data.appearance } : null)
          }
        />
      </Group>
      <Group title="Theme">
        <div class="themes" role="group" aria-label="Theme">
          {data.themes.map((theme) => (
            <ThemeTile
              key={theme.id}
              theme={theme}
              appearance={appearance}
              on={theme.id === selected}
              onPick={() => pick({ selected: theme.id })}
            />
          ))}
        </div>
        {data.broken.map((one) => (
          <div key={one.row} class="setting">
            <span class="problem">
              {one.name} couldn’t be read{one.why ? `: ${one.why}` : ''}
            </span>
            <button
              type="button"
              class="button small"
              onClick={() => void edit('theme.remove', { id: one.row })}
            >
              Remove
            </button>
          </div>
        ))}
        <button type="button" class="button theme-add" onClick={() => void bring()}>
          <Upload size={16} aria-hidden="true" /> Add a theme file
        </button>
      </Group>
      <TypeSettings />
      <RowSettings />
    </>
  );
}

function ThemeTile(props: {
  theme: Theme;
  appearance: Appearance;
  on: boolean;
  onPick: () => void;
}) {
  const { theme } = props;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const dark =
    (theme.locked ??
      (props.appearance === 'system'
        ? matchMedia('(prefers-color-scheme: dark)').matches
          ? 'dark'
          : 'light'
        : props.appearance)) === 'dark';
  const [paper, row, ink, accent] = dark ? theme.dark : theme.light;
  const save = async () => {
    const file = await edit<{ name: string; text: string }>('view.themeFile', { id: theme.id });
    if (file) download(file.name, file.text, 'application/json');
  };
  return (
    <div class="theme-tile">
      <button type="button" class="theme-pick" aria-pressed={props.on} onClick={props.onPick}>
        <span class="theme-look" style={{ background: paper }} aria-hidden="true">
          <span style={{ background: row }}>
            <span style={{ background: accent }} />
            <span style={{ background: ink }} />
          </span>
          <span style={{ background: row }}>
            <span style={{ background: ink }} />
          </span>
        </span>
        <span class="theme-name">
          <span>{theme.name}</span>
          {props.on ? <Check size={16} aria-hidden="true" /> : null}
        </span>
      </button>
      <IconButton
        icon={Ellipsis}
        label={`Options for ${theme.name}`}
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor ? (
        <Menu
          anchor={anchor}
          label={`Options for ${theme.name}`}
          onClose={() => setAnchor(null)}
          items={[
            { label: 'Save a copy to edit', icon: Download, onPick: () => void save() },
            ...(theme.row
              ? [
                  {
                    label: 'Remove',
                    icon: Trash2,
                    danger: true,
                    onPick: async () => {
                      const yes = await asked({
                        title: `Remove “${theme.name}”?`,
                        text: 'It goes from every device on your account.',
                        confirm: 'Remove',
                      });
                      if (!yes) return;
                      if ((await edit('theme.remove', { id: theme.row })) === undefined) return;
                      say({ text: `Removed ${theme.name}` });
                    },
                  },
                ]
              : []),
          ]}
        />
      ) : null}
    </div>
  );
}

function TypeSettings() {
  const [type, setType] = usePreference<Typography>('typography', {});
  const face = (label: string, field: 'bodyFamily' | 'displayFamily' | 'monoFamily') => (
    <Setting label={label}>
      <Dropdown
        label={label}
        value={type[field] ?? ''}
        options={[
          { value: '', label: 'The theme’s' },
          ...FAMILIES.filter(({ mono }) => field !== 'monoFamily' || mono).map(({ name }) => ({
            value: name,
            label: name,
          })),
        ]}
        onChange={(value) => setType({ ...type, [field]: value || undefined })}
      />
    </Setting>
  );
  return (
    <Group title="Text, in this browser">
      {face('Font', 'bodyFamily')}
      {face('Headings', 'displayFamily')}
      {face('Figures', 'monoFamily')}
      <Setting label="Size">
        <Dropdown
          label="Size"
          value={String(type.textScale ?? 1)}
          options={TEXT_SCALES.map((scale) => ({
            value: String(scale),
            label: scale === 1 ? 'Usual' : `${Math.round(scale * 100)}%`,
          }))}
          onChange={(value) => setType({ ...type, textScale: Number(value) })}
        />
      </Setting>
    </Group>
  );
}

function RowSettings() {
  const [framing, setFraming] = usePreference<Framing>('framing', 'tasks');
  const [effect, setEffect] = usePreference<Celebration>('celebration', 'strike');
  const [sound, setSound] = usePreference('celebrationSound', false);
  const sample = useRef<HTMLDivElement>(null);
  return (
    <Group title="Tasks, in this browser">
      <Setting label="Framed as">
        <Dropdown
          label="Framed as"
          value={framing}
          options={[
            { value: 'tasks', label: 'Every task a card' },
            { value: 'sections', label: 'Sections as cards' },
            { value: 'hairlines', label: 'Hairlines' },
          ]}
          onChange={(value) => setFraming(value as Framing)}
        />
      </Setting>
      <div ref={sample}>
        <Setting label="As one is finished">
          <Dropdown
            label="As one is finished"
            value={effect}
            options={CELEBRATIONS}
            onChange={(value) => {
              setEffect(value as Celebration);
              if (sample.current) play(sample.current);
            }}
          />
        </Setting>
      </div>
      <Switch
        label="Play a sound"
        on={sound}
        onChange={(on) => {
          setSound(on);
          if (on) chime();
        }}
      />
    </Group>
  );
}
