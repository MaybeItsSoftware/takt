// The theme in force: what the core resolved, as this page's colours, faces
// and sizes. The last one is kept as CSS, and public/theme.js puts it back
// before the page is first drawn.

import { useEffect } from 'preact/hooks';
import { useView } from '../client';
import { usePhone } from './parts';
import { usePreference } from './preferences';

export type Appearance = 'light' | 'dark' | 'system';

interface Face {
  families: string[];
  design: string;
}

export interface Drawn {
  id: string;
  appearance: Appearance;
  locked: 'light' | 'dark' | null;
  light: Record<string, string>;
  dark: Record<string, string>;
  radius: number;
  fonts: { body: Face; display: Face; mono: Face };
  sizes: { text: number; small: number; title: number };
}

/** This browser's own choice, when it has opted out of the shared one. */
export interface OwnChoice {
  selected?: string;
  appearance?: Appearance;
}

/** The reader's faces and size, over whichever theme is chosen, as the apps'
 * `ThemeTypographyOverride`. */
export interface Typography {
  bodyFamily?: string;
  displayFamily?: string;
  monoFamily?: string;
  textScale?: number;
}

export const TEXT_SCALES = [0.85, 0.9, 1, 1.1, 1.2, 1.3];

/** The families every Takt app carries (shared/fonts). */
export const FAMILIES = [
  { name: 'IBM Plex Sans', mono: false },
  { name: 'Inter', mono: false },
  { name: 'Geist', mono: false },
  { name: 'Arvo', mono: false },
  { name: 'Lilex', mono: true },
  { name: 'JetBrains Mono', mono: true },
  { name: 'Geist Mono', mono: true },
];

export type Framing = 'tasks' | 'sections' | 'hairlines';

const GENERIC: Record<string, string> = {
  serif: 'Georgia, serif',
  monospaced: 'ui-monospace, monospace',
  rounded: 'ui-rounded, system-ui, sans-serif',
};

function family(face: Face, chosen?: string): string {
  const names = [chosen, ...face.families.filter((name) => name !== chosen)].filter(Boolean);
  return [
    ...names.map((name) => `'${name!.replace(/['\\;{}<]/g, '')}'`),
    GENERIC[face.design] ?? 'system-ui, sans-serif',
  ].join(', ');
}

/** Twice the root's weight, so it stands over the sheet it is read before. */
const ROOT = ':root:root';

function css(drawn: Drawn, type: Typography): string {
  const block = (colours: Record<string, string>) =>
    Object.entries(colours)
      .map(([name, value]) => `--${name}:${value}`)
      .join(';');
  const scale = type.textScale ?? 1;
  const px = (size: number) => `${Math.round(size * scale * 2) / 2}px`;
  const rest = [
    `--radius:${Math.min(drawn.radius, 12)}px`,
    `--text:${px(drawn.sizes.text)}`,
    `--small:${px(drawn.sizes.small)}`,
    `--title:${px(drawn.sizes.title)}`,
    `--body-font:${family(drawn.fonts.body, type.bodyFamily)}`,
    `--display-font:${family(drawn.fonts.display, type.displayFamily)}`,
    `--mono-font:${family(drawn.fonts.mono, type.monoFamily)}`,
  ].join(';');
  const shade = { light: 'rgb(0 0 0 / 30%)', dark: 'rgb(0 0 0 / 50%)' };
  if (drawn.appearance !== 'system') {
    const one = drawn.appearance;
    return `${ROOT}{${block(drawn[one])};${rest};--shade:${shade[one]};color-scheme:${one}}`;
  }
  return (
    `${ROOT}{${block(drawn.light)};${rest};--shade:${shade.light};color-scheme:light}` +
    `@media (prefers-color-scheme:dark){${ROOT}{${block(drawn.dark)};--shade:${shade.dark};color-scheme:dark}}`
  );
}

const KEPT = 'takt.themeCss';

function apply(text: string, drawn: Drawn): void {
  let sheet = document.getElementById('takt-theme');
  if (!sheet) {
    sheet = document.createElement('style');
    sheet.id = 'takt-theme';
    document.head.append(sheet);
  }
  if (sheet.textContent !== text) sheet.textContent = text;
  try {
    localStorage.setItem(KEPT, text);
  } catch {
    // Drawn plain for a moment next time.
  }
  // The browser's own edges: an installed window's title bar, a phone's top.
  for (const meta of document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
    const dark = meta.media.includes('dark');
    const one = drawn.appearance === 'system' ? (dark ? 'dark' : 'light') : drawn.appearance;
    meta.content = drawn[one].panel;
  }
}

/** Keeps the page in the theme chosen, here or on another device. */
export function useTheme(): void {
  const phone = usePhone();
  const [own] = usePreference<OwnChoice | null>('ownTheme', null);
  const [type] = usePreference<Typography>('typography', {});
  const [framing] = usePreference<Framing>('framing', 'tasks');
  const { data } = useView<Drawn>('view.theme', { ...own, phone });
  useEffect(() => {
    if (data) apply(css(data, type), data);
  }, [data, type]);
  useEffect(() => {
    document.documentElement.dataset.framing = framing;
  }, [framing]);
}
