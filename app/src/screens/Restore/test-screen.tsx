/** Opens «Restore» as a user does, for tests. */
import { act, fireEvent, render, screen } from "@testing-library/react";

import { App } from "../../App";
import { useAppStore } from "../../store/app";
import { useRestoreView } from "../../store/restore-view";
import { backend, settled, type Answers } from "../../test-backend";
import { opened, options, restoring } from "./test-helpers";

export const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
export const body = () => plain(document.body.textContent);
export const button = (name: string | RegExp) => screen.getByRole("button", { name });
export const press = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await settled();
};
export const isOff = (element: HTMLElement) => element.getAttribute("aria-disabled") === "true";
/** Longer than the page waits before it plans again. */
export const pause = async () => {
  await act(() => new Promise((resolve) => setTimeout(resolve, 450)));
  await settled();
};
export const comeBack = async () => {
  fireEvent.focus(window);
  await settled();
};

/** Step 1. */
export async function openChoice(answers: Answers = {}) {
  const calls = backend({ ...restoring(), ...answers });
  render(<App />);
  act(() => {
    useAppStore.getState().go("restore");
  });
  await settled();
  return helpers(calls);
}

/** Step 2 with the answer of `restore_plan`. */
export async function openPlan(made?: unknown, answers: Answers = {}) {
  const all = await openChoice({ ...restoring(made), ...answers });
  await press("Открыть");
  await opened();
  return all;
}

function helpers(calls: [string, unknown][]) {
  const sent = (command: string) => calls.filter(([it]) => it === command).map(([, args]) => args);
  return {
    calls,
    sent,
    count: (command: string) => sent(command).length,
    /** The options of the last plan. */
    asked: () => options(sent("restore_plan").at(-1)),
  };
}

/** Opens all groups of the tree. */
export function expand(): void {
  act(() => {
    const { view } = useRestoreView.getState();
    for (const group of view?.tree.groups ?? []) {
      useRestoreView.getState().setOpen(group, true);
    }
  });
}
