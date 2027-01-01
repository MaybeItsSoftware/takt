// A list as an outline: tasks nested as deep as they go, folding.

import { ChevronDown, ChevronRight, ListTree } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import type { Outline, OutlineRow, Scope } from '../types';
import { edit, useLingering } from './actions';
import { AddTask } from './add';
import { Problem } from './app';
import { go } from './router';
import { isDone, TaskRow } from './row';
import { usePreference } from './preferences';

/** The rows drawn: nothing beneath a folded one, and nothing beneath a
 * finished one that is hidden, as the apps draw it. */
export function visible(
  rows: OutlineRow[],
  folded: ReadonlySet<string>,
  showFinished: boolean,
  lingering: ReadonlySet<string>,
): OutlineRow[] {
  const shown: OutlineRow[] = [];
  let below: number | null = null;
  for (const row of rows) {
    if (below !== null && row.depth > below) continue;
    below = null;
    if (!showFinished && row.status !== 'open' && !lingering.has(row.id)) {
      below = row.depth;
      continue;
    }
    if (folded.has(row.id)) below = row.depth;
    shown.push(row);
  }
  return shown;
}

export function OutlineView(props: {
  scope: Scope;
  selected: string | null;
  showFinished: boolean;
}) {
  const { scope } = props;
  const { data, error } = useView<Outline>('view.scope', scope);
  const lingering = useLingering();
  const [foldedIds, setFolded] = usePreference<string[]>('folded', []);
  const [dragged, setDragged] = useState<OutlineRow | null>(null);
  const [over, setOver] = useState<string | null>(null);
  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  const folded = new Set(foldedIds);
  const rows = visible(data.rows, folded, props.showFinished, lingering);
  const inList = scope.kind === 'list';
  const into = inList
    ? { listId: scope.listId, parentId: scope.entered, atTop: true }
    : { atTop: true };
  const fold = (id: string) =>
    setFolded(folded.has(id) ? foldedIds.filter((other) => other !== id) : [...foldedIds, id]);
  const siblings = (row: OutlineRow) =>
    dragged !== null && dragged.id !== row.id && dragged.parentId === row.parentId;
  const hidden = data.rows.some((row) => row.status !== 'open') && !props.showFinished;
  return (
    <div class="page">
      {scope.kind === 'filter' ? null : (
        <AddTask into={into} placeholder={inList ? 'Add a task' : 'Add a task to the Inbox'} main />
      )}
      {rows.length === 0 ? (
        <p class="empty">{hidden ? 'Everything here is done.' : 'Nothing here yet.'}</p>
      ) : null}
      <div class="rows">
        {rows.map((row) => (
          <div
            key={row.id}
            class={over === row.id ? 'drop-above' : undefined}
            draggable={inList}
            onDragStart={(event) => {
              event.dataTransfer?.setData('text/plain', row.title);
              setDragged(row);
            }}
            onDragEnd={() => {
              setDragged(null);
              setOver(null);
            }}
            onDragOver={(event) => {
              if (!siblings(row)) return;
              event.preventDefault();
              setOver(row.id);
            }}
            onDragLeave={() => setOver(null)}
            onDrop={(event) => {
              event.preventDefault();
              if (dragged) void edit('task.moveBefore', { id: dragged.id, beforeId: row.id });
              setOver(null);
            }}
          >
            <TaskRow
              row={row}
              selected={row.id === props.selected}
              list={!inList}
              order={inList}
              depth={row.depth}
              lead={
                row.children > 0 && !isDone(row) ? `${row.childrenDone} of ${row.children}` : null
              }
              before={
                inList ? (
                  row.hasChildren ? (
                    <button
                      type="button"
                      class="fold"
                      aria-expanded={!folded.has(row.id)}
                      aria-label={`Subtasks of ${row.title}`}
                      onClick={(event) => {
                        event.stopPropagation();
                        fold(row.id);
                      }}
                    >
                      {folded.has(row.id) ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
                    </button>
                  ) : (
                    <span class="fold" />
                  )
                ) : null
              }
              after={
                row.isList ? (
                  <button
                    type="button"
                    class="button small"
                    onClick={(event) => {
                      event.stopPropagation();
                      go({
                        at: 'scope',
                        view: 'outline',
                        scope: { kind: 'list', listId: row.listId, entered: row.id },
                      });
                    }}
                  >
                    <ListTree size={14} aria-hidden="true" /> Open list
                  </button>
                ) : null
              }
            />
          </div>
        ))}
      </div>
    </div>
  );
}
