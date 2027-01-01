// A question with more answers than yes, asked from anywhere and answered in
// a dialog: `await question({ … })` is the choice, or nothing.

import { useEffect, useRef, useState } from 'preact/hooks';

export interface Question {
  title: string;
  text?: string;
  choices: { value: string; label: string; detail?: string; danger?: boolean }[];
}

interface Asked extends Question {
  answer: (value: string | null) => void;
}

let asked: Asked | null = null;
let draw: (() => void) | null = null;

export function question(next: Question): Promise<string | null> {
  asked?.answer(null);
  return new Promise((resolve) => {
    const mine: Asked = {
      ...next,
      answer: (value) => {
        // One answered late mustn't take down the question after it.
        if (asked === mine) {
          asked = null;
          draw?.();
        }
        resolve(value);
      },
    };
    asked = mine;
    draw?.();
  });
}

/** Where questions are drawn: once, by the frame. */
export function Questions() {
  const [, changed] = useState(0);
  useEffect(() => {
    draw = () => changed((count) => count + 1);
    draw();
    return () => void (draw = null);
  }, []);
  return asked ? <Dialog key={asked.title} asked={asked} /> : null;
}

function Dialog(props: { asked: Asked }) {
  const { asked } = props;
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => box.current?.showModal(), []);
  return (
    <dialog
      ref={box}
      class="ask question"
      aria-label={asked.title}
      onClose={() => asked.answer(null)}
    >
      <h2>{asked.title}</h2>
      {asked.text ? <p>{asked.text}</p> : null}
      <div class="question-choices">
        {asked.choices.map((choice) => (
          <button
            key={choice.value}
            type="button"
            class={`button ${choice.danger ? 'danger' : ''}`}
            onClick={() => asked.answer(choice.value)}
          >
            <span>{choice.label}</span>
            {choice.detail ? <small>{choice.detail}</small> : null}
          </button>
        ))}
        <button type="button" class="button" onClick={() => asked.answer(null)}>
          Cancel
        </button>
      </div>
    </dialog>
  );
}
