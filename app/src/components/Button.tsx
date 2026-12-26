import type { ComponentProps } from "react";

/** A button without the accent fill: a screen has only one of those (SPEC-11 §4.11). */
export function Button({ type = "button", ...props }: ComponentProps<"button">) {
  return (
    <button
      type={type}
      className="h-8 min-w-8 shrink-0 rounded-control border border-control bg-surface px-3 hover:bg-hover"
      {...props}
    />
  );
}
