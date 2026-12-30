import { ChevronDown, ChevronRight, type LucideIcon } from "lucide-react";
import { createElement, type MouseEvent, type ReactNode } from "react";

import type { CheckState } from "../../lib/results/numbers";
import type { Row } from "../../lib/results/rows";
import { TriCheckbox } from "../TriCheckbox";
import type { Place, TreeNode } from ".";
import { GROUP_HEIGHT, ITEM_HEIGHT } from "./sizes";

/** What a row of a tree can do. */
export interface RowActions<N> {
  onFocus: (node: N) => void;
  onToggle: (node: N) => void;
  onOpen: (node: N, open: boolean) => void;
  onDetails: (node: N) => void;
}

interface Props<N extends TreeNode> extends Place, CheckState, RowActions<N> {
  row: Row<N>;
  /** Names its parts: `title`, `state`, `size`, `note` and those of its own cells. */
  id: (part: string) => string;
  /** The class of the grid with its columns. */
  grid: string;
  /** `data-return-focus` of the row with the focus. */
  returnFocus: string;
  /** Parts that say more than the name of the row. */
  about: string[];
  /** Its details are open. */
  inDetails: boolean;
  muted?: boolean;
  icon: LucideIcon;
  title: string;
  /** For screen readers, if no cell has the part `state`. */
  state?: string | undefined;
  /** Small text after the title. */
  note?: ReactNode;
  /** The cells after the title. */
  children: ReactNode;
}

/** One row of a tree. It has the focus itself, its cells never do (SPEC-11 §4.10). */
export function RowFrame<N extends TreeNode>(props: Props<N>) {
  const { row, rowIndex, top, tabStop, id, grid, returnFocus, about, inDetails } = props;
  const { muted = false, icon, title, state, note, checked, disabled, children } = props;
  const { onFocus, onToggle, onOpen, onDetails } = props;
  const { node, level, position, siblings, open } = row;
  const group = node.kind === "group";
  const Chevron = open ? ChevronDown : ChevronRight;
  const stop = (event: MouseEvent) => {
    event.stopPropagation();
  };
  return (
    <div
      role="row"
      aria-rowindex={rowIndex}
      aria-level={level}
      aria-setsize={siblings}
      aria-posinset={position}
      aria-expanded={open}
      aria-labelledby={`${id("title")} ${id("state")} ${id("size")}`}
      aria-describedby={about.map(id).join(" ")}
      tabIndex={tabStop ? 0 : -1}
      data-key={node.key}
      data-return-focus={tabStop ? returnFocus : undefined}
      style={{ transform: `translateY(${String(top)}px)`, height: group ? GROUP_HEIGHT : ITEM_HEIGHT }}
      className={`${grid} absolute inset-x-0 top-0 pr-3 -outline-offset-2 ${inDetails ? "bg-selected" : "hover:bg-hover"} ${muted ? "text-text-secondary" : ""}`}
      onFocus={() => {
        onFocus(node);
      }}
      onMouseDown={(event) => {
        // A cell under the mouse must not take the focus.
        event.preventDefault();
        event.currentTarget.focus({ preventScroll: true });
      }}
      onClick={() => {
        if (!group) {
          onDetails(node);
        } else if (open !== undefined) {
          onOpen(node, !open);
        }
      }}
    >
      {/* The whole cell is the target: at least 24 × 24 px. */}
      <span
        role="gridcell"
        className="grid h-full place-items-center"
        onClick={(event) => {
          stop(event);
          onToggle(node);
        }}
      >
        <TriCheckbox checked={checked} disabled={disabled} labelledBy={id("title")} />
      </span>
      <span
        role="gridcell"
        className="flex min-w-0 items-center pr-3"
        style={{ paddingLeft: (level - 1) * 20 }}
      >
        <span
          aria-hidden
          className="grid h-6 w-5 shrink-0 place-items-center"
          onClick={(event) => {
            if (open !== undefined) {
              stop(event);
              onOpen(node, !open);
            }
          }}
        >
          {open !== undefined && <Chevron className="size-4" />}
        </span>
        {createElement(icon, {
          "aria-hidden": true,
          className: "mr-2 size-4 shrink-0 text-text-secondary",
        })}
        <span id={id("title")} title={title} className={`truncate ${level === 1 ? "font-semibold" : ""}`}>
          {title}
        </span>
        {state !== undefined && (
          <span id={id("state")} className="sr-only">
            {state}
          </span>
        )}
        <span
          id={id("note")}
          className="ml-3 min-w-0 shrink-[4] truncate text-caption text-text-secondary empty:hidden"
        >
          {note}
        </span>
      </span>
      {children}
    </div>
  );
}
