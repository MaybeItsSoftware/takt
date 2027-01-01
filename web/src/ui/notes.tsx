// A task's notes at full size, written and read.

import { X } from 'lucide-preact';
import { lazy, Suspense } from 'preact/compat';
import { useEffect, useRef, useState } from 'preact/hooks';
import { IconButton, Segments, useDraft } from './parts';

// The Markdown parser is most of a page's weight again, so it comes with the
// first preview.
const Markdown = lazy(() => import('./markdown'));

export function NotesDialog(props: {
  title: string;
  value: string;
  onSave: (notes: string) => void;
  onClose: () => void;
}) {
  const box = useRef<HTMLDialogElement>(null);
  const writing = useRef<HTMLTextAreaElement>(null);
  const draft = useDraft(props.value, props.onSave);
  const [view, setView] = useState<'write' | 'read'>('write');
  useEffect(() => {
    box.current?.showModal();
    writing.current?.focus();
  }, []);
  return (
    <dialog ref={box} class="notes-dialog" aria-label="Notes" onClose={props.onClose}>
      <header class="bar">
        <h2>{props.title}</h2>
        <Segments
          label="Notes"
          value={view}
          options={[
            { value: 'write', label: 'Write' },
            { value: 'read', label: 'Preview' },
          ]}
          onChange={setView}
        />
        <IconButton icon={X} label="Close notes" onClick={() => box.current?.close()} />
      </header>
      {view === 'write' ? (
        <textarea
          ref={writing}
          aria-label="Notes, full size"
          placeholder="Notes"
          value={draft.text}
          onInput={(event) => draft.type(event.currentTarget.value)}
          onBlur={draft.commit}
        />
      ) : (
        <div class="notes-read">
          <Suspense fallback={null}>
            {draft.text.trim() ? <Markdown text={draft.text} /> : <p class="empty">No notes yet.</p>}
          </Suspense>
        </div>
      )}
    </dialog>
  );
}
