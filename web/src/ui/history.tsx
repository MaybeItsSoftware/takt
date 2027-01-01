// The steps undo knows, and going back to one.

import { useView } from '../client';
import { edit, say } from './actions';

interface Step {
  id: string;
  label: string;
  undone: boolean;
  changes: number;
}

export function HistoryList(props: { onDone: () => void }) {
  const { data } = useView<Step[]>('view.history');
  if (!data) return null;
  if (data.length === 0) return <p class="empty">Nothing to undo yet.</p>;
  const now = data.findIndex((step) => !step.undone);
  return (
    <div class="choices">
      {data.map((step, at) => (
        <button
          key={step.id}
          type="button"
          class={`choice ${step.undone ? 'undone' : ''}`}
          data-first={at === now ? true : undefined}
          aria-current={at === now ? 'step' : undefined}
          onClick={async () => {
            props.onDone();
            if (at === now) return;
            const label = await edit<string>('history.goTo', { id: step.id });
            if (label) say({ text: step.undone ? `Redid up to ${label}` : `Went back to ${label}` });
          }}
        >
          <span>{step.label}</span>
          {at === now || step.undone ? (
            <span class="choice-detail">{at === now ? 'Now' : 'Undone'}</span>
          ) : null}
        </button>
      ))}
    </div>
  );
}
