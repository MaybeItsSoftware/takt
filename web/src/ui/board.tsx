// A list, or everything, as cards in the board's columns.

import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  ChevronRight,
  Columns3,
  EllipsisVertical,
  Pencil,
  Plus,
  SlidersHorizontal,
  Trash2,
} from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import type { Board, Card, Column, Scope } from '../types';
import { edit, say, toggle, undo, useLingering } from './actions';
import { AddTask } from './add';
import { Problem } from './app';
import { useDrag } from './drag';
import { askFirst, askName } from './panes';
import { IconButton, Menu, Tick, type MenuItem } from './parts';
import { usePreference } from './preferences';
import { openTask } from './router';
import { Facts, isDone, TaskMenu } from './row';
import { openRules } from './rules';

export function BoardView(props: { scope: Scope; selected: string | null; showFinished: boolean }) {
  const { scope } = props;
  const { data, error } = useView<Board>('view.board', scope);
  const lingering = useLingering();
  const drag = useDrag(
    (id, drop) => move(id, drop.zone.slice(7), drop.before),
    (_, drop) => drop.zone.startsWith('column:'),
  );
  if (error) return <Problem text={error.message} />;
  if (!data) return null;

  const move = (id: string, columnId: string, beforeId: string | null) =>
    void edit('task.toColumn', { id, key: data.key, columnId, beforeId });
  const shown = (column: Column) =>
    column.cards.filter(
      (card) => props.showFinished || card.status === 'open' || lingering.has(card.id),
    );
  return (
    <div class="board">
      {data.columns.map((column, index) => {
        const cards = shown(column);
        const over = drag.drop?.zone === `column:${column.id}` ? drag.drop : null;
        return (
          <section
            key={column.id}
            class={`column ${over ? 'over' : ''}`}
            aria-label={column.title}
            {...drag.zone(`column:${column.id}`)}
          >
            <div class="column-head">
              <h2>{column.title}</h2>
              <span class="count">{cards.length}</span>
              <ColumnMenu
                column={column}
                scope={scope}
                first={index === 0}
                last={index === data.columns.length - 1}
              />
            </div>
            <div class="cards">
              {cards.map((card) => (
                <div
                  key={card.id}
                  class={`card-place ${over?.before === card.id ? 'drop-above' : ''} ${
                    drag.dragged === card.id ? 'dragged' : ''
                  }`}
                  {...drag.item(card.id, card.title)}
                >
                  <CardView
                    card={card}
                    scope={scope}
                    selected={props.selected}
                    showFinished={props.showFinished}
                    columns={data.columns.filter((other) => other.id !== column.id)}
                    onMove={(to) => move(card.id, to, null)}
                  />
                </div>
              ))}
            </div>
            {scope.kind === 'filter' || column.rule ? null : (
              <AddTask
                label={`Add a card to ${column.title}`}
                placeholder="Add a card"
                into={{
                  ...(scope.kind === 'list'
                    ? { listId: scope.listId, parentId: scope.entered }
                    : {}),
                  boardKey: data.key,
                  columnId: column.id,
                }}
              />
            )}
          </section>
        );
      })}
      <button
        type="button"
        class="button add-column"
        onClick={() =>
          askName('New column', 'Add', (name) => void edit('column.add', { scope, name }))
        }
      >
        <Plus size={16} aria-hidden="true" /> Add a column
      </button>
      {drag.ghost}
    </div>
  );
}

function ColumnMenu(props: { column: Column; scope: Scope; first: boolean; last: boolean }) {
  const { column, scope } = props;
  const { id, title } = column;
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const shift = (by: number) => void edit('column.shift', { scope, id, by });
  const remove = async () => {
    if ((await edit('column.delete', { scope, id })) === undefined) return;
    say({ text: `Deleted ${title}`, undo: () => void undo() });
  };
  const count = column.cards.length;
  const items: MenuItem[] = [
    {
      label: 'Rename',
      icon: Pencil,
      onPick: () =>
        askName(
          'Rename column',
          'Rename',
          (name) => void edit('column.rename', { scope, id, name }),
          title,
        ),
    },
    {
      label: 'What goes in it',
      icon: SlidersHorizontal,
      onPick: () => void openRules({ scope, columnId: id }),
    },
    {
      label: 'Add a column after it',
      icon: Columns3,
      onPick: () =>
        askName('New column', 'Add', (name) => void edit('column.add', { scope, name, after: id })),
    },
    ...(props.first ? [] : [{ label: 'Move left', icon: ArrowLeft, onPick: () => shift(-1) }]),
    ...(props.last ? [] : [{ label: 'Move right', icon: ArrowRight, onPick: () => shift(1) }]),
    ...(props.first && props.last
      ? []
      : [
          {
            label: 'Delete',
            icon: Trash2,
            danger: true,
            apart: true,
            onPick: () =>
              count === 0
                ? void remove()
                : askFirst(
                    `Delete “${title}”?`,
                    `Its ${count === 1 ? 'card goes' : `${count} cards go`} to the first column.`,
                    'Delete',
                    () => void remove(),
                  ),
          },
        ]),
  ];
  return (
    <>
      <IconButton
        icon={EllipsisVertical}
        label={`Options for ${title}`}
        expanded={anchor !== null}
        onClick={(event) => setAnchor(event.currentTarget as HTMLElement)}
      />
      {anchor ? (
        <Menu
          anchor={anchor}
          label={`Options for ${title}`}
          items={items}
          onClose={() => setAnchor(null)}
        />
      ) : null}
    </>
  );
}

function CardView(props: {
  card: Card;
  scope: Scope;
  selected: string | null;
  showFinished: boolean;
  columns: Column[];
  onMove: (column: string) => void;
}) {
  const { card } = props;
  const lingering = useLingering();
  const [opened, setOpened] = usePreference<string[]>('openedCards', []);
  const open = opened.includes(card.id);
  const done = isDone(card) || lingering.has(card.id);
  const moves: MenuItem[] = props.columns.map((column) => ({
    label: `Move to ${column.title}`,
    icon: Columns3,
    onPick: () => props.onMove(column.id),
  }));
  const beneath = card.beneath.filter(
    (row) => props.showFinished || row.status === 'open' || lingering.has(row.id),
  );
  const flip = () =>
    setOpened(open ? opened.filter((id) => id !== card.id) : [...opened, card.id]);
  return (
    <div class={`card ${props.selected === card.id ? 'selected' : ''} ${done ? 'done' : ''}`}>
      <div class="card-head" data-task={card.id} onClick={() => openTask(card.id)}>
        <Tick
          done={done}
          cancelled={card.status === 'cancelled'}
          label={done ? `Reopen ${card.title}` : `Complete ${card.title}`}
          onToggle={() => void toggle(card)}
        />
        <button
          type="button"
          class="row-open"
          onClick={(event) => {
            event.stopPropagation();
            openTask(card.id);
          }}
        >
          <span class="row-title">{card.title}</span>
          <Facts row={card} list={props.scope.kind !== 'list'} />
        </button>
        <TaskMenu
          row={card}
          more={[
            ...moves,
            ...(card.beneath.length === 0
              ? [{ label: 'Add a subtask', icon: Plus, onPick: () => setOpened([...opened, card.id]) }]
              : []),
          ]}
        />
      </div>
      {card.beneath.length ? (
        <button type="button" class="card-fold" aria-expanded={open} onClick={flip}>
          {open ? (
            <ChevronDown size={14} aria-hidden="true" />
          ) : (
            <ChevronRight size={14} aria-hidden="true" />
          )}
          {card.children > 0
            ? `${card.childrenDone} of ${card.children} done`
            : `${card.beneath.length} beneath`}
        </button>
      ) : null}
      {open ? (
        <div class="beneath" data-no-drag>
          {beneath.map((row) => {
            const ticked = isDone(row) || lingering.has(row.id);
            return (
              <div
                key={row.id}
                class={`beneath-row ${ticked ? 'done' : ''} ${props.selected === row.id ? 'selected' : ''}`}
                style={{ paddingLeft: `calc(${row.depth} * var(--indent))` }}
                data-task={row.id}
              >
                <Tick
                  done={ticked}
                  cancelled={row.status === 'cancelled'}
                  label={ticked ? `Reopen ${row.title}` : `Complete ${row.title}`}
                  onToggle={() => void toggle(row)}
                />
                <button type="button" class="row-open" onClick={() => openTask(row.id)}>
                  <span class="row-title">{row.title}</span>
                </button>
              </div>
            );
          })}
          <AddTask
            label={`Add a subtask to ${card.title}`}
            placeholder="Add a subtask"
            into={{ listId: card.listId, parentId: card.id }}
          />
        </div>
      ) : null}
    </div>
  );
}
