import { Check, Circle } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

interface Props extends Omit<ComponentProps<"input">, "className" | "ref" | "type"> {
  type: "checkbox" | "radio";
  label: ReactNode;
  /** Secondary text after the label; a part of the accessible name too. */
  hint?: ReactNode;
}

const BOX =
  "peer size-4 appearance-none border border-control bg-surface checked:border-accent checked:bg-accent disabled:bg-hover disabled:checked:border-control disabled:checked:bg-control";
const MARK = "pointer-events-none absolute hidden text-on-accent peer-checked:block";

/** A checkbox or a radio button with its label; the whole line is clickable. */
export function Choice({ type, label, hint, ...input }: Props) {
  const radio = type === "radio";
  return (
    <label className="flex min-h-7 w-fit items-center gap-2 has-disabled:text-text-secondary">
      <span className="relative grid size-4 shrink-0 place-items-center">
        <input
          type={type}
          className={`${BOX} ${radio ? "rounded-full" : "rounded-control"}`}
          {...input}
        />
        {radio ? (
          <Circle aria-hidden className={`${MARK} size-1.5 fill-current`} />
        ) : (
          <Check aria-hidden strokeWidth={3} className={`${MARK} size-3`} />
        )}
      </span>
      <span>
        {label}
        {hint !== undefined && <span className="text-text-secondary"> · {hint}</span>}
      </span>
    </label>
  );
}
