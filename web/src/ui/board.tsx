// A list, or everything, as cards in the board's columns.

import { Columns3, CornerDownRight } from 'lucide-preact';
import { useState } from 'preact/hooks';
import { useView } from '../client';
import type { Board, Card, Column, Scope } from '../types';
import { edit, toggle, useLingering } from './actions';
import { AddTask } from './add';
import { Problem } from './app';
import { Tick, type MenuItem } from './parts';
import { openTask } from './router';
import { Facts, isDone, TaskMenu } from './row';

export function BoardView(props: { scope: Scope; selected: string | null; showFinished: boolean }) {
  const { scope } = props;
  const { data, error } = useView<Board>('view.board', scope);
  const lingering = useLingering();
  const [dragged, setDragged] = useState<string | null>(null);
  const [over, setOver] = useState<{ column: string; card: string | null } | null>(null);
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
      {data.columns.map((column) => {
        const cards = shown(column);
        return (
          <section
            key={column.id}
            class={`column ${over?.column === column.id ? 'over' : ''}`}
            aria-label={column.title}
            onDragOver={(event) => {
              if (!dragged) return;
              event.preventDefault();
              const card = (event.target as HTMLElement).closest<HTMLElement>('[data-task]');
              const at = card && card.dataset.task !== dragged ? (card.dataset.task ?? null) : null;
              if (over?.column !== column.id || over.card !== at) {
                setOver({ column: column.id, card: at });
              }
            }}
            onDrop={(event) => {
              event.preventDefault();
              if (dragged) move(dragged, column.id, over?.card ?? null);
              setDragged(null);
              setOver(null);
            }}
          >
            <div class="column-head">
              <h2>{column.title}</h2>
              <span class="count">{cards.length}</span>
            </div>
            <div class="cards">
              {cards.map((card) => (
                <CardView
                  key={card.id}
                  card={card}
                  scope={scope}
                  selected={card.id === props.selected}
                  lingering={lingering.has(card.id)}
                  target={over?.column === column.id && over.card === card.id}
                  columns={data.columns.filter((other) => other.id !== column.id)}
                  onMove={(to) => move(card.id, to, null)}
                  onDrag={(on) => {
                    setDragged(on ? card.id : null);
                    if (!on) setOver(null);
                  }}
                />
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
    </div>
  );
}

function CardView(props: {
  card: Card;
  scope: Scope;
  selected: boolean;
  lingering: boolean;
  target: boolean;
  columns: Column[];
  onMove: (column: string) => void;
  onDrag: (on: boolean) => void;
}) {
  const { card } = props;
  const done = isDone(card) || props.lingering;
  const moves: MenuItem[] = props.columns.map((column) => ({
    label: `Move to ${column.title}`,
    icon: Columns3,
    onPick: () => props.onMove(column.id),
  }));
  return (
    <div
      class={`card ${props.selected ? 'selected' : ''} ${done ? 'done' : ''} ${props.target ? 'drop-above' : ''}`}
      data-task={card.id}
      draggable
      onDragStart={(event) => {
        event.dataTransfer?.setData('text/plain', card.title);
        props.onDrag(true);
      }}
      onDragEnd={() => props.onDrag(false)}
      onClick={() => openTask(card.id)}
    >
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
        {card.children > 0 ? (
          <span class="facts">
            <span>
              <CornerDownRight size={12} aria-hidden="true" /> {card.childrenDone} of{' '}
              {card.children} done
            </span>
          </span>
        ) : null}
      </button>
      <TaskMenu row={card} more={moves} />
    </div>
  );
}
