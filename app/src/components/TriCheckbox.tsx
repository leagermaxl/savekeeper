import { Check, Minus } from "lucide-react";

import type { CheckState } from "../lib/results/numbers";

interface Props extends CheckState {
  /** Id of the text that is its name. */
  labelledBy: string;
}

/**
 * The checkbox of a row. It never gets the focus, the row has it (SPEC-11 §4.10); the cell
 * around it is what the user clicks. `forced-color-adjust-none`: the system colors come from
 * `tokens.css`.
 */
export function TriCheckbox({ checked, disabled, labelledBy }: Props) {
  const Mark = checked === "mixed" ? Minus : Check;
  const filled = disabled ? "border-control bg-control" : "border-accent bg-accent";
  const empty = disabled ? "border-control bg-hover" : "border-control bg-surface";
  return (
    <span
      role="checkbox"
      aria-checked={checked}
      aria-disabled={disabled || undefined}
      aria-labelledby={labelledBy}
      tabIndex={-1}
      className={`grid size-4 place-items-center rounded-control border forced-color-adjust-none ${checked === false ? empty : filled}`}
    >
      {checked !== false && (
        <Mark aria-hidden strokeWidth={3} className="size-3 text-on-accent" />
      )}
    </span>
  );
}
