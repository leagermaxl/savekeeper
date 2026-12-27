/** Helpers of the tests of «Results». */
import { act, fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";

import { App } from "../../App";
import type { Finding, ScanReport } from "../../bindings";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";
import { backend, settled, type Answers } from "../../test-backend";
import { app, finding, report, selection, stats } from "../../test-findings";

/** Height of the tree: jsdom has no layout. */
export const HEIGHT = 600;

export function mockLayout(): void {
  const size = (value: number) => ({ configurable: true, get: () => value });
  Object.defineProperties(HTMLElement.prototype, {
    offsetHeight: size(HEIGHT),
    offsetWidth: size(1000),
    clientHeight: size(HEIGHT),
  });
  Element.prototype.scrollTo = function scrollTo(this: Element, options?: ScrollToOptions | number) {
    const top = typeof options === "object" ? (options.top ?? 0) : 0;
    if (top !== this.scrollTop) {
      this.scrollTop = top;
      // A browser tells about it later, not from inside the call.
      queueMicrotask(() => {
        fireEvent.scroll(this);
      });
    }
  };
  Element.prototype.scrollIntoView = vi.fn();
}

const code = app("code", "VS Code");
/**
 * As a tree:
 * - game saves: ELDEN RING, Hades;
 * - settings: VS Code (Keys, Settings), Total Commander, Windows (a bundle instead of the list,
 *   the hosts file);
 * - keys: SSH.
 */
export const FINDINGS: Finding[] = [
  finding("elden", { category: "game_save", title: "ELDEN RING", default_selected: true, stats: stats(1000) }),
  finding("hades", { category: "game_save", title: "Hades", stats: stats(500), tags: ["conflict"] }),
  finding("settings", { title: "Settings", app: code, default_selected: true }),
  finding("keys", { title: "Keys", app: code, default_selected: true }),
  finding("total", { title: "Total Commander", tags: ["needs_elevation"], requires_elevation: true }),
  finding("windows", { title: "Windows", default_selected: true, children: ["bundle", "hosts"] }),
  finding("bundle", { title: "Bundle", tags: ["alternative"] }),
  finding("hosts", { title: "Hosts", tags: ["nested"] }),
  finding("ssh", { title: "SSH", category: "credentials", default_selected: true }),
];

/** Opens «Results» with a report. */
export async function open(findings: Finding[] | ScanReport = FINDINGS, answers: Answers = {}) {
  const dto = Array.isArray(findings) ? report(findings) : findings;
  const calls = backend({
    get_report: dto,
    get_selection: selection(dto),
    update_selection: null,
    reset_selection: null,
    ...answers,
  });
  render(<App />);
  act(() => {
    useAppStore.getState().go("results");
  });
  await settled();
  return calls;
}

/** The screen with a backend whose report and selection the test changes. */
export async function openChanging(findings: Finding[] = FINDINGS, answers: Answers = {}) {
  let dto: ScanReport = report(findings);
  let selected = selection(dto).selected;
  const calls = await open(dto, {
    get_report: () => dto,
    get_selection: () => selection(dto, selected),
    update_selection: (args: unknown) => {
      const { changes } = args as { changes: { id: string; selected: boolean }[] };
      for (const { id, selected: now } of changes) {
        selected = selected.filter((it) => it !== id);
        if (now) {
          selected.push(id);
        }
      }
      return selection(dto).totals;
    },
    ...answers,
  });
  return {
    calls,
    count: (command: string) => calls.filter(([it]) => it === command).length,
    /** What Rust has now. */
    change: (next: Finding[], select: string[] = []) => {
      dto = report(next);
      selected = [...selected, ...select].filter((id) => next.some((it) => it.id === id));
    },
    selected: () => selected,
  };
}

export const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
export const grid = () => screen.getByRole("treegrid");
/** Rows in the page without the header. */
export const domRows = () => [...grid().querySelectorAll<HTMLElement>("[data-key]")];
export const keys = () => domRows().map((it) => it.dataset["key"]);
export function row(key: string): HTMLElement {
  const it = domRows().find((element) => element.dataset["key"] === key);
  if (!it) {
    throw new Error(`no row ${key} among ${keys().join(", ")}`);
  }
  return it;
}
export const box = (key: string) => {
  const it = row(key).querySelector('[role="checkbox"]');
  if (!it) {
    throw new Error(`no checkbox in ${key}`);
  }
  return it;
};
export const checked = (key: string) => box(key).getAttribute("aria-checked");
/** Uses a checkbox with the mouse. */
export const check = (key: string) => fireEvent.click(box(key));
export const focusRow = (key: string) => {
  act(() => {
    row(key).focus();
  });
};
/** The key of the row with the focus of the page. */
export const focused = () => (document.activeElement as HTMLElement | null)?.dataset["key"];
export const key = (name: string, more: KeyboardEventInit = {}) =>
  fireEvent.keyDown(document.activeElement ?? document.body, { key: name, ...more });
export const attribute = (rowKey: string, name: string) => row(rowKey).getAttribute(`aria-${name}`);

export const search = () => screen.getByRole<HTMLInputElement>("searchbox");
export const find = (text: string) => {
  fireEvent.change(search(), { target: { value: text } });
  fireEvent.keyDown(search(), { key: "Enter" });
};
export const press = (name: string | RegExp) => {
  fireEvent.click(screen.getByRole("button", { name }));
};
export const expandAll = () => {
  act(() => {
    const { view, setOpen } = useResultsStore.getState();
    const [root] = view?.tree.roots ?? [];
    if (view && root) {
      const { groups, byId } = view.tree;
      useResultsStore.setState({ opened: new Set([...groups.map((it) => it.key), ...byId.keys()]) });
      // One change builds the rows again.
      setOpen(root, true);
    }
  });
};
/** What the bottom bar says. */
export const total = () => plain(screen.getByText(/^Выбрано: \d.* · /).textContent);
export const updates = (calls: [string, unknown][]) =>
  calls.filter(([command]) => command === "update_selection" || command === "reset_selection");
/** The delay before a batch, and the answer. */
export const batch = () => act(() => new Promise((resolve) => setTimeout(resolve, 200)));
