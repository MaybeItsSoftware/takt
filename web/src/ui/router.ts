// Where you are, in the address bar, so Back, reload and links all work.

import { useEffect, useState } from 'preact/hooks';
import type { Scope } from '../types';

export type Place =
  | { at: 'today' }
  | { at: 'search' }
  | { at: 'focus' }
  | { at: 'review' }
  | { at: 'settings'; page?: string }
  | { at: 'scope'; scope: Scope; view: ScopeView };

export type ScopeView = 'outline' | 'board' | 'matrix';

export interface Route {
  place: Place;
  /** The task open in the details pane. */
  task: string | null;
}

export function parse(url: URL): Route {
  const task = url.searchParams.get('task');
  const parts = url.pathname.split('/').filter(Boolean).map(decodeURIComponent);
  const last = parts[parts.length - 1];
  const view: ScopeView = last === 'board' || last === 'matrix' ? last : 'outline';
  if (view !== 'outline') parts.pop();
  const [first, id, inside, entered] = parts;
  if (first === 'search' || first === 'focus' || first === 'review') {
    return { place: { at: first }, task };
  }
  if (first === 'settings') return { place: { at: 'settings', page: id }, task };
  if (first === 'everything') {
    return { place: { at: 'scope', scope: { kind: 'everything' }, view }, task };
  }
  if (first === 'filter' && id) {
    return { place: { at: 'scope', scope: { kind: 'filter', id }, view }, task };
  }
  if (first === 'list' && id) {
    const scope: Scope =
      inside === 'in' && entered
        ? { kind: 'list', listId: id, entered }
        : { kind: 'list', listId: id };
    return { place: { at: 'scope', scope, view }, task };
  }
  return { place: { at: 'today' }, task };
}

export function pathOf(place: Place): string {
  if (place.at !== 'scope') return `/${place.at}`;
  const { scope, view } = place;
  const base =
    scope.kind === 'everything'
      ? '/everything'
      : scope.kind === 'filter'
        ? `/filter/${scope.id}`
        : `/list/${scope.listId}${scope.entered ? `/in/${scope.entered}` : ''}`;
  return view === 'outline' ? base : `${base}/${view}`;
}

const MOVED = 'takt:moved';

export function go(place: Place): void {
  history.pushState(null, '', pathOf(place));
  dispatchEvent(new Event(MOVED));
}

/** Opens a task beside whatever is drawn. From one task to another replaces,
 * so Back closes the pane rather than walking through every task looked at. */
export function openTask(id: string): void {
  const url = new URL(location.href);
  const already = url.searchParams.get('task');
  if (already === id) return;
  url.searchParams.set('task', id);
  if (already) history.replaceState(history.state, '', url);
  else history.pushState({ opened: true }, '', url);
  dispatchEvent(new Event(MOVED));
}

export function closeTask(): void {
  if (!new URL(location.href).searchParams.has('task')) return;
  if ((history.state as { opened?: boolean } | null)?.opened) {
    history.back();
    return;
  }
  // Arrived with the task already open, from a link or a reload.
  history.replaceState(null, '', location.pathname);
  dispatchEvent(new Event(MOVED));
}

export function useRoute(): Route {
  const [route, setRoute] = useState(() => parse(new URL(location.href)));
  useEffect(() => {
    const moved = () => setRoute(parse(new URL(location.href)));
    addEventListener('popstate', moved);
    addEventListener(MOVED, moved);
    return () => {
      removeEventListener('popstate', moved);
      removeEventListener(MOVED, moved);
    };
  }, []);
  return route;
}
