import { forwardRef, useId, type ReactNode } from "react";

import { ErrorText } from "./ErrorText";

interface Props {
  label: string;
  value: string;
  /** Why the value is not accepted. */
  error?: unknown;
  /** Id of a text about the field. */
  describedBy?: string | undefined;
  onChange: (value: string) => void;
  /** The user has gone to another control; another window does not count. */
  onLeave?: () => void;
  /** The password of something that has one already. */
  known?: boolean;
  /** The user wants to see it. */
  visible?: boolean;
  /** After the field. */
  children?: ReactNode;
}

/** A new password, or one that is `known`. The value belongs to the parent, which must keep it nowhere but in its state. */
export const PasswordField = forwardRef<HTMLInputElement, Props>(function PasswordField(
  { label, value, error, describedBy, onChange, onLeave, known = false, visible = false, children },
  ref,
) {
  const id = useId();
  const errorId = `${id}-error`;
  const about = [error !== undefined && errorId, describedBy].filter(Boolean).join(" ");
  return (
    <div>
      <div className="flex items-center gap-2">
        <label htmlFor={id} className={known ? "shrink-0" : "w-20 shrink-0"}>
          {label}
        </label>
        <input
          ref={ref}
          id={id}
          type={visible ? "text" : "password"}
          autoComplete={known ? "off" : "new-password"}
          spellCheck={false}
          className="h-8 w-64 rounded-control border border-control bg-surface px-2 aria-invalid:border-danger"
          aria-invalid={error !== undefined}
          aria-describedby={about || undefined}
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
          }}
          onBlur={(event) => {
            if (document.activeElement !== event.target) {
              onLeave?.();
            }
          }}
        />
        {children}
      </div>
      {error !== undefined && (
        <div id={errorId} className={known ? "mt-1" : "mt-1 ml-22"}>
          <ErrorText error={error} />
        </div>
      )}
    </div>
  );
});
