import { useAppStore, type Screen } from "../store/app";

/** Controls that led away from the screens on the way back, by their `data-return-focus`. */
const left = new Map<Screen, string>();

// The store tells before React changes the page: the control is still there.
useAppStore.subscribe((now, before) => {
  if (now.screen === before.screen) {
    return;
  }
  left.delete(before.screen);
  const active = document.activeElement;
  const name = active instanceof HTMLElement ? active.dataset["returnFocus"] : undefined;
  if (name !== undefined && now.back.includes(before.screen)) {
    left.set(before.screen, name);
  }
  for (const screen of [...left.keys()]) {
    if (screen !== now.screen && !now.back.includes(screen)) {
      left.delete(screen);
    }
  }
});

/**
 * The control of the open screen that the user left it with, after «Back» (SPEC-11 §4.17). Only
 * once: whatever comes next has nothing to do with the way back.
 */
export function takeReturnFocus(): HTMLElement | null {
  const { screen } = useAppStore.getState();
  const name = left.get(screen);
  left.delete(screen);
  return name === undefined
    ? null
    : document.querySelector<HTMLElement>(`[data-return-focus="${name}"]`);
}
