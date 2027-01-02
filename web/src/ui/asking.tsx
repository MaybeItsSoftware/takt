// A question asked from code rather than from a component: `if (await asked(…))`.

import { useEffect, useState } from 'preact/hooks';
import { Ask } from './parts';

interface Question {
  title: string;
  text: string;
  confirm: string;
}

let open: (Question & { answer: (yes: boolean) => void }) | null = null;
let draw: (() => void) | undefined;

export function asked(question: Question): Promise<boolean> {
  return new Promise((resolve) => {
    open?.answer(false);
    open = { ...question, answer: resolve };
    draw?.();
  });
}

/** Drawn once, by the app's frame. */
export function Asking() {
  const [, redraw] = useState(0);
  useEffect(() => {
    draw = () => redraw((count) => count + 1);
    return () => void (draw = undefined);
  }, []);
  if (!open) return null;
  const question = open;
  const answer = (yes: boolean) => {
    question.answer(yes);
    if (open === question) open = null;
    draw?.();
  };
  return (
    <Ask
      key={question.title}
      title={question.title}
      text={question.text}
      confirm={question.confirm}
      onConfirm={() => answer(true)}
      // The dialog closes before it confirms, so give that its turn.
      onClose={() => setTimeout(() => answer(false))}
    />
  );
}
