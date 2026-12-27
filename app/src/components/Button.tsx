import { forwardRef, type ComponentProps } from "react";

/** A screen has only one `primary` button (SPEC-11 §4.11). */
type Variant = "default" | "primary" | "link";

const BOX = "h-8 min-w-8 shrink-0 rounded-control border px-3";

/** `forced-color-adjust-none`: the system colors come from `tokens.css`, but without the
    background that Windows contrast themes put behind the text. */
const LOOK: Record<Variant, string> = {
  default: `${BOX} border-control bg-surface hover:bg-hover disabled:bg-hover disabled:text-text-secondary aria-disabled:bg-hover aria-disabled:text-text-secondary`,
  primary: `${BOX} forced-color-adjust-none border-accent bg-accent px-4 font-semibold text-on-accent aria-disabled:border-control aria-disabled:bg-surface aria-disabled:text-text-secondary`,
  // 24 px high: the line of text around it is lower.
  link: "-my-0.5 min-h-6 shrink-0 rounded-control text-accent underline underline-offset-2",
};

interface Props extends Omit<ComponentProps<"button">, "className" | "ref"> {
  variant?: Variant;
}

export const Button = forwardRef<HTMLButtonElement, Props>(function Button(
  { type = "button", variant = "default", ...props },
  ref,
) {
  return <button ref={ref} type={type} className={LOOK[variant]} {...props} />;
});
