import { useEffect, useId, useRef } from "react";

import { Button } from "./Button";

interface Props {
  question: string;
  /** The safe answer: it gets the focus, Esc means the same. */
  cancel: string;
  confirm: string;
  onCancel: () => void;
  onConfirm: () => void;
}

/** A question in the place of the button that has raised it. */
export function ConfirmInline({ question, cancel, confirm, onCancel, onConfirm }: Props) {
  const id = useId();
  const safe = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    safe.current?.focus();
  }, []);

  // On the window: a click on the text takes the focus away from the buttons.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented && !event.isComposing) {
        event.preventDefault();
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [onCancel]);

  return (
    <div role="group" aria-labelledby={id}>
      <p id={id} className="font-semibold">
        {question}
      </p>
      <div className="mt-3 flex gap-2">
        <Button ref={safe} onClick={onCancel}>
          {cancel}
        </Button>
        <Button onClick={onConfirm}>{confirm}</Button>
      </div>
    </div>
  );
}
