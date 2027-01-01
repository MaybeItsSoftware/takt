// A list as an outline: tasks nested as deep as they go, folding, and
// dragged to where they belong.

import {
  ArrowDownToLine,
  ArrowUpToLine,
  ChevronDown,
  ChevronRight,
  CornerDownRight,
  ListPlus,
  ListTree,
  Pencil,
  SquareCheck,
} from 'lucide-preact';
import { Fragment } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { call, useView } from '../client';
import type { Outline, OutlineRow, Scope, Sidebar } from '../types';
import { edit, moveToList, useLingering } from './actions';
import { AddTask, useUsualList } from './add';
import { Problem } from './app';
import { useDrag, type Drop } from './drag';
import { takeOut } from './listmenus';
import { listUnder, setTaskOver } from './listtree';
import { useDraft, type MenuItem } from './parts';
import { usePreference } from './preferences';
import { go } from './router';
import { isDone, TaskRow } from './row';

/** The rows drawn: nothing beneath a folded one, and nothing beneath one
 * that is hidden, finished or still to start, as the apps draw it. */
export function visible(
  rows: OutlineRow[],
  folded: ReadonlySet<string>,
  showFinished: boolean,
  lingering: ReadonlySet<string>,
  hideLater = false,
): OutlineRow[] {
  const shown: OutlineRow[] = [];
  let below: number | null = null;
  for (const row of rows) {
    if (below !== null && row.depth > below) continue;
    below = null;
    const hidden = row.status === 'open' ? hideLater && row.startsLater : !showFinished;
    if (hidden && !lingering.has(row.id)) {
      below = row.depth;
      continue;
    }
    if (folded.has(row.id)) below = row.depth;
    shown.push(row);
  }
  return shown;
}

/** How far sideways a row is pulled for each level it goes in or out. */
const PULL = 26;

/** A task being typed beside another. */
interface Draft {
  row: OutlineRow;
  where: 'above' | 'below' | 'inside';
  /** The last one added this way, which the next goes after. */
  last: string | null;
}

const HEADINGS = { blocked: 'Blocked', later: 'Later' };

export function OutlineView(props: {
  scope: Scope;
  selected: string | null;
  showFinished: boolean;
}) {
  const { scope } = props;
  const { data, error } = useView<Outline>('view.scope', scope);
  const { data: side } = useView<Sidebar>('view.sidebar');
  const lingering = useLingering();
  const usual = useUsualList();
  const [foldedIds, setFolded] = usePreference<string[]>('folded', []);
  const [hideLater] = usePreference('hideLater', false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const [landing, setLanding] = useState<{ depth: number } | null>(null);
  const inList = scope.kind === 'list';
  const folded = new Set(foldedIds);
  const rows = data
    ? visible(data.rows, folded, props.showFinished, lingering, hideLater)
    : [];
  const unfold = (id: string) => setFolded(foldedIds.filter((other) => other !== id));

  const dropped = (id: string, drop: Drop) => ({
    scope,
    drawn: rows.map((row) => row.id),
    id,
    beforeId: drop.before,
    pull: Math.trunc(drop.dx / PULL),
  });
  const drag = useDrag(
    (id, drop) => {
      const list = side?.lists.find((one) => one.id === listUnder(drop));
      const row = rows.find((one) => one.id === id);
      if (list && row) return void moveToList(row, list);
      void (async () => {
        const args = dropped(id, drop);
        // Into a folded row it would vanish, so that one opens.
        const to = await call<{ parentId: string | null } | null>('view.drop', args);
        if (to?.parentId && folded.has(to.parentId)) unfold(to.parentId);
        await edit('outline.drop', args);
      })();
    },
    (_, drop) => (drop.zone === 'outline' && inList) || listUnder(drop) !== null,
  );
  // The line is drawn where the core says it would land.
  const asked =
    drag.dragged && drag.drop?.zone === 'outline'
      ? JSON.stringify(dropped(drag.dragged, drag.drop))
      : null;
  useEffect(() => {
    if (!asked) return setLanding(null);
    let current = true;
    call<{ depth: number } | null>('view.drop', JSON.parse(asked)).then(
      (to) => current && setLanding(to),
      () => current && setLanding(null),
    );
    return () => void (current = false);
  }, [asked]);
  const overList = drag.dragged ? listUnder(drag.drop) : null;
  useEffect(() => {
    setTaskOver(overList);
    return () => setTaskOver(null);
  }, [overList]);

  if (error) return <Problem text={error.message} />;
  if (!data) return null;
  const into = inList
    ? { listId: scope.listId, parentId: scope.entered, atTop: true }
    : { atTop: true };
  const fold = (id: string) => (folded.has(id) ? unfold(id) : setFolded([...foldedIds, id]));
  const hidden = data.rows.length > rows.length && !data.rows.some((row) => row.status === 'open');

  const begin = (row: OutlineRow, where: Draft['where']) => {
    if (where === 'inside' && folded.has(row.id)) unfold(row.id);
    setDraft({ row, where, last: null });
  };
  /** Which drawn row the draft comes after; -1 for ahead of them all. */
  const draftAfter = (): number | null => {
    if (!draft) return null;
    const last = rows.findIndex((row) => row.id === draft.last);
    const at = last >= 0 && draft.where !== 'above' ? last : rows.findIndex((row) => row.id === draft.row.id);
    if (at < 0) return rows.length - 1;
    if (draft.where === 'above') return at - 1;
    let end = at;
    while (rows[end + 1]?.depth > rows[at].depth) end += 1;
    return end;
  };
  const draftInto = () => {
    const { row, where, last } = draft!;
    const beside = { listId: row.listId, parentId: where === 'inside' ? row.id : row.parentId };
    if (last) return { ...beside, afterId: last };
    if (where === 'inside') return beside;
    if (where === 'below') return { ...beside, afterId: row.id };
    const siblings = data.rows.filter((other) => other.parentId === row.parentId);
    const previous = siblings[siblings.findIndex((other) => other.id === row.id) - 1];
    return previous ? { ...beside, afterId: previous.id } : { ...beside, atTop: true };
  };
  const at = draftAfter();
  const drafting = draft ? (
    <div
      key="draft"
      class="draft"
      style={{
        marginLeft: `calc(${draft.row.depth + (draft.where === 'inside' ? 1 : 0)} * var(--indent))`,
      }}
    >
      <AddTask
        label={
          draft.where === 'inside'
            ? `Add a subtask to ${draft.row.title}`
            : `Add a task ${draft.where} ${draft.row.title}`
        }
        placeholder={draft.where === 'inside' ? 'Add a subtask' : 'Add a task'}
        into={draftInto()}
        onAdded={(id) => setDraft((now) => now && { ...now, last: id })}
        onLeave={() => setDraft(null)}
      />
    </div>
  ) : null;

  const more = (row: OutlineRow): MenuItem[] => [
    { label: 'Rename', icon: Pencil, onPick: () => setNaming(row.id) },
    ...(inList
      ? [
          { label: 'Add one above', icon: ArrowUpToLine, onPick: () => begin(row, 'above') },
          { label: 'Add one below', icon: ArrowDownToLine, onPick: () => begin(row, 'below') },
          { label: 'Add a subtask', icon: CornerDownRight, onPick: () => begin(row, 'inside') },
          {
            label: row.isList ? 'Turn into a task' : 'Turn into a list',
            icon: row.isList ? SquareCheck : ListTree,
            onPick: () =>
              void edit('task.kind', { id: row.id, kind: row.isList ? 'task' : 'list' }),
          },
          {
            label: 'Take out as a list',
            icon: ListPlus,
            onPick: () => void takeOut(row.id, row.title),
          },
        ]
      : []),
  ];
  // Its box is already in by its own depth.
  const line = (place: 'above' | 'below', beside: number) =>
    landing ? (
      <span
        class={`drop-line ${place}`}
        style={{ left: `calc(${landing.depth - beside} * var(--indent))` }}
      />
    ) : null;
  const lineAt = landing && asked ? (drag.drop?.before ?? 'end') : null;
  return (
    <div class="page outline" {...drag.zone('outline')}>
      {scope.kind === 'filter' ? null : (
        <AddTask
          into={into}
          placeholder={inList ? 'Add a task' : `Add a task to ${usual?.name ?? 'the Inbox'}`}
          main
        />
      )}
      {rows.length === 0 ? (
        <p class="empty">{hidden ? 'Everything here is done.' : 'Nothing here yet.'}</p>
      ) : null}
      <div class="rows">
        {at === -1 ? drafting : null}
        {rows.map((row, index) => (
          <Fragment key={row.id}>
            {row.heading ? (
              <h2
                class="rows-heading"
                style={{ marginLeft: `calc(${row.depth} * var(--indent))` }}
              >
                {HEADINGS[row.heading]}
              </h2>
            ) : null}
            <div
              class={`outline-row ${drag.dragged === row.id ? 'dragged' : ''}`}
              data-depth={row.depth}
              style={{ marginLeft: `calc(${row.depth} * var(--indent))` }}
              {...drag.item(row.id, row.title)}
              onDblClick={() => setNaming(row.id)}
            >
              {lineAt === row.id ? line('above', row.depth) : null}
              {lineAt === 'end' && index === rows.length - 1 ? line('below', row.depth) : null}
              <TaskRow
                row={row}
                selected={row.id === props.selected}
                list={!inList}
                order={inList}
                more={more(row)}
                title={
                  naming === row.id ? <Renaming row={row} onDone={() => setNaming(null)} /> : null
                }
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
            {at === index ? drafting : null}
          </Fragment>
        ))}
      </div>
      {drag.ghost}
    </div>
  );
}

/** A task's title typed where it stands. */
function Renaming(props: { row: OutlineRow; onDone: () => void }) {
  const { row } = props;
  const input = useRef<HTMLInputElement>(null);
  const draft = useDraft(
    row.title,
    (title) => title.trim() && void edit('task.edit', { id: row.id, patch: { title } }),
  );
  useEffect(() => input.current?.select(), []);
  return (
    <input
      ref={input}
      type="text"
      class="field renaming"
      aria-label={`Rename ${row.title}`}
      value={draft.text}
      onClick={(event) => event.stopPropagation()}
      onInput={(event) => draft.type(event.currentTarget.value)}
      onBlur={() => {
        draft.commit();
        props.onDone();
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === 'Escape') draft.drop();
        if (event.key === 'Enter' || event.key === 'Escape') event.currentTarget.blur();
      }}
    />
  );
}
