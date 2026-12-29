import { useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { SaveError } from "./save";

interface Props {
  /** «Pattern» by default. */
  label?: string;
  /** Why the last value was not saved. */
  error: unknown;
  pending: boolean;
  /** `moveFocus`: with Enter, not because the user has gone somewhere else. */
  onSave: (pattern: string, moveFocus: boolean) => void;
  onClose: (moveFocus: boolean) => void;
  /**
   * The value that is being saved was changed: it is withdrawn, the new one can be saved at once.
   * Without this a new value waits until the old one is saved.
   */
  onWithdraw?: () => void;
}

/**
 * A pattern, or another value, being typed. Enter or leaving the field saves it, Esc closes the
 * field. A wrong one stays there with an explanation.
 */
export function PatternField({ label, error, pending, onSave, onClose, onWithdraw }: Props) {
  const { t } = useTranslation();
  const [value, setValue] = useState("");
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  /** The value that is being saved or was refused: leaving the field does not send it again. */
  const sent = useRef<string>();
  useEffect(() => {
    input.current?.focus();
  }, []);

  const finish = (entered: boolean) => {
    // `pending` may still be the one of a value that was withdrawn a moment ago.
    const free = !pending || (onWithdraw !== undefined && sent.current === undefined);
    if (value.trim() === "") {
      onClose(entered);
    } else if (free && (entered || value !== sent.current)) {
      sent.current = value;
      onSave(value, entered);
    }
  };
  return (
    <div className="min-w-60 flex-1">
      <div className="flex items-center gap-2">
        <label htmlFor={id}>{label ?? t("screen.settings.pattern")}</label>
        <input
          ref={input}
          id={id}
          type="text"
          autoComplete="off"
          spellCheck={false}
          className="h-8 min-w-0 flex-1 rounded-control border border-control bg-surface px-2 font-mono text-caption select-text aria-invalid:border-danger"
          aria-invalid={Boolean(error)}
          aria-describedby={error ? `${id}-error` : undefined}
          value={value}
          onChange={(event) => {
            setValue(event.target.value);
            if (pending && onWithdraw && sent.current !== undefined) {
              sent.current = undefined;
              onWithdraw();
            }
          }}
          onKeyDown={(event) => {
            // The keys of an input method are not for the field.
            if (event.nativeEvent.isComposing) {
              return;
            }
            if (event.key === "Enter") {
              finish(true);
            } else if (event.key === "Escape") {
              // Not the whole screen.
              event.preventDefault();
              sent.current = value;
              onClose(true);
            }
          }}
          onBlur={(event) => {
            // Another window is open now, the field still has the focus.
            if (document.activeElement !== event.target) {
              finish(false);
            }
          }}
        />
      </div>
      <div id={`${id}-error`}>
        <SaveError error={error} />
      </div>
    </div>
  );
}
