// A scope's tasks by how urgent and how important they are. Each is dragged
// to its quarter, and up and down within it.

import { Grid2x2, Grid2x2X } from 'lucide-preact';
import { useView } from '../client';
import type { Row, Scope } from '../types';
import { edit, toggle, useLingering } from './actions';
import { Problem } from './app';
import { useDrag } from './drag';
import { Tick, type MenuItem } from './parts';
import { openTask } from './router';
import { Facts, isDone, TaskMenu } from './row';

interface Matrix {
  unplaced: Row[];
  quarters: Row[][];
}

/** In the core's order, and as the apps name them. */
const QUARTERS = [
  { title: 'Do now', note: 'Urgent and important' },
  { title: 'Schedule', note: 'Important, not urgent' },
  { title: 'Delegate', note: 'Urgent, not important' },
  { title: 'Eliminate', note: 'Neither' },
];

export function MatrixView(props: {
  scope: Scope;
  selected: string | null;
  showFinished: boolean;
}) {
  const { data, error } = useView<Matrix>('view.matrix', props.scope);
  const lingering = useLingering();
  const drag = useDrag(
    (id, drop) => place(id, quarterOf(drop.zone), drop.before),
    (_, drop) => drop.zone === 'unplaced' || drop.zone.startsWith('quarter:'),
  );
  if (error) return <Problem text={error.message} />;
  if (!data) return null;

  const quarterOf = (zone: string) => (zone === 'unplaced' ? null : Number(zone.slice(8)));
  const place = (id: string, quarter: number | null, before: string | null = null) => {
    if (quarter === null) return void edit('matrix.place', { id, quarter });
    const order = data.quarters[quarter].map((row) => row.id).filter((other) => other !== id);
    const at = before ? order.indexOf(before) : order.length;
    order.splice(at, 0, id);
    void edit('matrix.place', { id, quarter, order });
  };
  const shown = (rows: Row[]) =>
    rows.filter((row) => props.showFinished || row.status === 'open' || lingering.has(row.id));
  const cards = (rows: Row[], zone: string, quarter: number | null) =>
    shown(rows).map((row) => {
      const done = isDone(row) || lingering.has(row.id);
      const over = drag.drop?.zone === zone && quarter !== null && drag.drop.before === row.id;
      const more: MenuItem[] = [
        ...QUARTERS.flatMap(({ title }, index) =>
          index === quarter
            ? []
            : [{ label: title, icon: Grid2x2, onPick: () => place(row.id, index) }],
        ),
        ...(quarter === null
          ? []
          : [
              {
                label: 'Take off the matrix',
                icon: Grid2x2X,
                onPick: () => place(row.id, null),
              },
            ]),
      ];
      return (
        <div
          key={row.id}
          class={`card-place ${over ? 'drop-above' : ''} ${drag.dragged === row.id ? 'dragged' : ''}`}
          {...drag.item(row.id, row.title)}
        >
          <div
            class={`card ${props.selected === row.id ? 'selected' : ''} ${done ? 'done' : ''}`}
            data-task={row.id}
            onClick={() => openTask(row.id)}
          >
            <div class="card-head">
              <Tick
                done={done}
                cancelled={row.status === 'cancelled'}
                label={done ? `Reopen ${row.title}` : `Complete ${row.title}`}
                onToggle={() => void toggle(row)}
              />
              <button
                type="button"
                class="row-open"
                onClick={(event) => {
                  event.stopPropagation();
                  openTask(row.id);
                }}
              >
                <span class="row-title">{row.title}</span>
                <Facts row={row} list={props.scope.kind !== 'list'} />
              </button>
              <TaskMenu row={row} more={more} />
            </div>
          </div>
        </div>
      );
    });
  const unplaced = shown(data.unplaced);
  return (
    <div class="matrix">
      <section
        class={`quarter unplaced ${drag.drop?.zone === 'unplaced' ? 'over' : ''}`}
        aria-label="Not placed"
        {...drag.zone('unplaced')}
      >
        <div class="column-head">
          <h2>Not placed</h2>
          <span class="count">{unplaced.length}</span>
        </div>
        <div class="cards">
          {cards(data.unplaced, 'unplaced', null)}
          {unplaced.length ? null : <p class="quiet quarter-note">Everything is placed.</p>}
        </div>
      </section>
      <div class="quarters">
        {QUARTERS.map(({ title, note }, index) => {
          const zone = `quarter:${index}`;
          return (
            <section
              key={title}
              class={`quarter ${drag.drop?.zone === zone ? 'over' : ''}`}
              aria-label={title}
              {...drag.zone(zone)}
            >
              <div class="column-head">
                <h2>{title}</h2>
                <span class="count">{shown(data.quarters[index]).length}</span>
              </div>
              <div class="cards">
                {cards(data.quarters[index], zone, index)}
                {shown(data.quarters[index]).length ? null : (
                  <p class="quiet quarter-note">{note}</p>
                )}
              </div>
            </section>
          );
        })}
      </div>
      {drag.ghost}
    </div>
  );
}
