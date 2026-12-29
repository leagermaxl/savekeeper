import { useMutation } from "@tanstack/react-query";
import { useId, useRef, type ReactNode } from "react";

import type { SettingsDto } from "../../../bindings";
import { PatternField } from "../PatternField";

/** No address and no model looks like this. */
const OTHER = "\u0000";

export interface Option {
  value: string;
  text: string;
}

interface Props {
  label: string;
  value: string;
  options: Option[];
  disabled: boolean;
  onSelect: (value: string) => void;
  /** Lets the user type a value that is not in the list. */
  other?: {
    option: string;
    field: string;
    /** The field is open. */
    open: boolean;
    onOpen: (open: boolean) => void;
    /** Saves what was typed; an error stays below the field. */
    onEnter: (value: string) => Promise<SettingsDto>;
    /** What was entered and is not saved yet must not be saved any more. */
    onCancel?: () => void;
    /** Shown while it is being saved. */
    pending?: string;
  };
  /** Beside the label, «Saved». */
  children?: ReactNode;
}

/** A list that saves the choice at once, with a field for everything else. */
export function SelectOther(props: Props) {
  const { label, value, options, disabled, onSelect, other, children } = props;
  const id = useId();
  const select = useRef<HTMLSelectElement>(null);
  const enter = useMutation({ mutationFn: (text: string) => other?.onEnter(text) ?? never() });
  /** What was entered is on its way; `enter.isPending` says so a moment later. */
  const entered = useRef(false);
  const withdraw = () => {
    if (entered.current) {
      entered.current = false;
      other?.onCancel?.();
    }
    enter.reset();
  };
  const close = (moveFocus: boolean) => {
    other?.onOpen(false);
    withdraw();
    if (moveFocus) {
      select.current?.focus();
    }
  };
  return (
    <div>
      <div className="mb-1 flex gap-3">
        <label htmlFor={id} className="font-semibold">
          {label}
        </label>
        {children}
      </div>
      <select
        ref={select}
        id={id}
        disabled={disabled}
        value={other?.open ? OTHER : value}
        className="h-8 w-full rounded-control border border-control bg-surface px-2 hover:bg-hover disabled:bg-hover disabled:text-text-secondary"
        onChange={(event) => {
          const chosen = event.target.value;
          if (chosen === OTHER) {
            other?.onOpen(true);
          } else {
            close(false);
            onSelect(chosen);
          }
        }}
      >
        {options.map((it) => (
          <option key={it.value} value={it.value}>
            {it.text}
          </option>
        ))}
        {other && <option value={OTHER}>{other.option}</option>}
      </select>
      {other?.open && (
        <div className="mt-2">
          <PatternField
            label={other.field}
            error={enter.error}
            pending={enter.isPending}
            onSave={(text, moveFocus) => {
              entered.current = true;
              // Only the last one of several gets here.
              enter.mutate(text, {
                onSuccess: () => {
                  entered.current = false;
                  close(moveFocus);
                },
                onError: () => {
                  entered.current = false;
                },
              });
            }}
            onClose={close}
            onWithdraw={withdraw}
          />
        </div>
      )}
      <p role="status" className="mt-1 text-text-secondary empty:hidden">
        {enter.isPending && other?.pending}
      </p>
    </div>
  );
}

function never(): Promise<SettingsDto> {
  return Promise.reject(new Error("there is no field"));
}
