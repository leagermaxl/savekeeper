import { TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";

interface Props {
  /** With a background of its own, for what concerns the whole program. */
  banner?: boolean;
  id?: string;
  children: ReactNode;
}

/** Text in the color of a warning, with an icon: the color is never the only sign. */
export function Warning({ banner = false, id, children }: Props) {
  const box = banner ? "rounded-panel border border-warning bg-warning-bg p-3" : "";
  return (
    <p id={id} className={`flex gap-2 text-warning ${box}`}>
      <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
      <span>{children}</span>
    </p>
  );
}
