// Dragging, the same by mouse, pen and touch: rows in an order, cards among
// columns, tasks among the matrix's quarters, lists among folders.
//
// What can be dragged carries `{...drag.item(id)}`; what it can be dropped
// in carries `{...drag.zone(name)}`. A mouse drags once it has moved a little;
// a finger has to hold still first, so the page still scrolls.

import { createPortal } from 'preact/compat';
import { useEffect, useRef, useState } from 'preact/hooks';

export interface Drop {
  /** The zone under the pointer. */
  zone: string;
  /** The item it would go above; nothing for the end of the zone. */
  before: string | null;
  /** The item it would go below; nothing for the top of the zone. */
  after: string | null;
  /** The item the pointer is over the middle of, for dropping into one. */
  onto: string | null;
  /** How far sideways it has been pulled, for choosing a depth. */
  dx: number;
}

const HOLD_MS = 350;
const STILL_PX = 8;
const EDGE = 56;

interface Held {
  id: string;
  label: string;
  pointer: number;
  from: { x: number; y: number };
  at: { x: number; y: number };
  on: boolean;
}

const scrolls = (flow: string) => flow === 'auto' || flow === 'scroll';
const scroller = (from: Element | null): Element | null => {
  for (let at = from; at; at = at.parentElement) {
    if (scrolls(getComputedStyle(at).overflowY) && at.scrollHeight > at.clientHeight) return at;
  }
  return document.scrollingElement;
};
/** What scrolls sideways there: a board's columns, when they don't all fit. */
const sideways = (from: Element | null): Element | null => {
  for (let at = from; at; at = at.parentElement) {
    if (scrolls(getComputedStyle(at).overflowX) && at.scrollWidth > at.clientWidth) return at;
  }
  return null;
};

/** Where a pointer is among the zones and items on the page. */
function find(held: Held): Drop | null {
  const { x, y } = held.at;
  const zone = document
    .elementsFromPoint(x, y)
    .map((element) => element.closest<HTMLElement>('[data-drag-zone]'))
    .find((element) => element !== null);
  if (!zone) return null;
  let before: string | null = null;
  let after: string | null = null;
  let onto: string | null = null;
  for (const item of zone.querySelectorAll<HTMLElement>('[data-drag-item]')) {
    if (item.closest('[data-drag-zone]') !== zone) continue;
    const id = item.dataset.dragItem!;
    if (id === held.id) continue;
    const box = item.getBoundingClientRect();
    if (box.height === 0) continue;
    if (y >= box.top + box.height / 4 && y <= box.bottom - box.height / 4) onto = id;
    if (y < box.top + box.height / 2) {
      before = id;
      break;
    }
    after = id;
  }
  return { zone: zone.dataset.dragZone!, before, after, onto, dx: x - held.from.x };
}

export function useDrag(
  onDrop: (id: string, drop: Drop) => void,
  /** Whether it may be dropped there; nothing is drawn or done where not. */
  allowed: (id: string, drop: Drop) => boolean = () => true,
) {
  const held = useRef<Held | null>(null);
  const [drawn, setDrawn] = useState<{ held: Held; drop: Drop | null } | null>(null);
  const latest = useRef({ onDrop, allowed });
  latest.current = { onDrop, allowed };
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  const begin = (id: string, event: PointerEvent) => {
    if (event.button !== 0 || held.current) return;
    const target = event.target as HTMLElement;
    const item = event.currentTarget as HTMLElement;
    // A row inside a draggable row is the one meant; text boxes select text.
    if (target.closest('input, textarea, [data-no-drag]')) return;
    if (target.closest('[data-drag-item]') !== item) return;
    const touch = event.pointerType === 'touch';
    const now: Held = {
      id,
      label: item.dataset.dragLabel ?? '',
      pointer: event.pointerId,
      from: { x: event.clientX, y: event.clientY },
      at: { x: event.clientX, y: event.clientY },
      on: false,
    };
    held.current = now;
    let frame = 0;
    const where = () => {
      const drop = find(now);
      return drop && latest.current.allowed(now.id, drop) ? drop : null;
    };
    const draw = () => setDrawn({ held: { ...now }, drop: where() });
    const start = () => {
      now.on = true;
      getSelection()?.removeAllRanges();
      document.documentElement.classList.add('dragging');
      if (touch) navigator.vibrate?.(10);
      draw();
      const roll = () => {
        const box = scroller(document.elementFromPoint(now.at.x, now.at.y));
        if (box) {
          const edge = box === document.scrollingElement
            ? { top: 0, bottom: innerHeight }
            : box.getBoundingClientRect();
          const by = now.at.y < edge.top + EDGE ? -8 : now.at.y > edge.bottom - EDGE ? 8 : 0;
          if (by) {
            const was = box.scrollTop;
            box.scrollTop += by;
            if (box.scrollTop !== was) draw();
          }
        }
        const across = sideways(document.elementFromPoint(now.at.x, now.at.y));
        if (across) {
          const edge = across.getBoundingClientRect();
          const by = now.at.x < edge.left + EDGE ? -8 : now.at.x > edge.right - EDGE ? 8 : 0;
          const was = across.scrollLeft;
          if (by) across.scrollLeft += by;
          if (across.scrollLeft !== was) draw();
        }
        frame = requestAnimationFrame(roll);
      };
      frame = requestAnimationFrame(roll);
    };
    const hold = touch ? setTimeout(start, HOLD_MS) : undefined;
    const end = (dropped: boolean) => {
      clearTimeout(hold);
      cancelAnimationFrame(frame);
      removeEventListener('pointermove', moved);
      removeEventListener('pointerup', up);
      removeEventListener('pointercancel', cancelled);
      removeEventListener('touchmove', still);
      removeEventListener('keydown', escaped, true);
      removeEventListener('contextmenu', menu, true);
      document.documentElement.classList.remove('dragging');
      stop.current = null;
      held.current = null;
      const drop = dropped && now.on ? where() : null;
      setDrawn(null);
      if (now.on) {
        // The click that ends a drag opens nothing.
        const swallow = (click: Event) => {
          click.stopPropagation();
          click.preventDefault();
        };
        addEventListener('click', swallow, { capture: true, once: true });
        setTimeout(() => removeEventListener('click', swallow, true), 50);
      }
      if (drop) latest.current.onDrop(now.id, drop);
    };
    const moved = (move: PointerEvent) => {
      if (move.pointerId !== now.pointer) return;
      now.at = { x: move.clientX, y: move.clientY };
      const far = Math.hypot(now.at.x - now.from.x, now.at.y - now.from.y) > (touch ? STILL_PX : 4);
      if (!now.on) {
        if (!far) return;
        if (touch) return end(false);
        start();
      }
      draw();
    };
    const up = (event: PointerEvent) => event.pointerId === now.pointer && end(true);
    const cancelled = (event: PointerEvent) => event.pointerId === now.pointer && end(false);
    // Once it is being dragged the finger moves the row, not the page.
    const still = (event: TouchEvent) => now.on && event.preventDefault();
    const menu = (event: Event) => touch && event.preventDefault();
    const escaped = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || !now.on) return;
      event.stopPropagation();
      end(false);
    };
    addEventListener('pointermove', moved);
    addEventListener('pointerup', up);
    addEventListener('pointercancel', cancelled);
    addEventListener('touchmove', still, { passive: false });
    addEventListener('keydown', escaped, true);
    addEventListener('contextmenu', menu, true);
    stop.current = () => end(false);
  };

  return {
    /** What is being dragged, and where it would go. */
    dragged: drawn?.held.id ?? null,
    drop: drawn?.drop ?? null,
    item: (id: string, label = '') => ({
      'data-drag-item': id,
      'data-drag-label': label,
      onPointerDown: (event: PointerEvent) => begin(id, event),
      // The browser's own dragging of links and images would take over.
      onDragStart: (event: Event) => event.preventDefault(),
    }),
    zone: (name: string) => ({ 'data-drag-zone': name }),
    /** What follows the pointer: draw it once, anywhere. */
    ghost: drawn ? (
      createPortal(
        <div
          class="drag-ghost"
          aria-hidden="true"
          style={{ transform: `translate(${drawn.held.at.x + 12}px, ${drawn.held.at.y + 8}px)` }}
        >
          {drawn.held.label}
        </div>,
        document.querySelector('dialog[open]') ?? document.body,
      )
    ) : null,
  };
}
