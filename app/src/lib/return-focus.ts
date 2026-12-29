import { useAppStore, type Screen } from "../store/app";

/** A control by its `data-return-focus`, and which one if there are several with it. */
interface Place {
  name: string;
  index: number;
}

/** Controls that led away from the screens on the way back. */
const left = new Map<Screen, Place>();
/** The control of the open screen that was not there yet when the screen opened. */
let late: Place | undefined;

const all = (name: string) =>
  [...document.querySelectorAll<HTMLElement>("[data-return-focus]")].filter(
    (it) => it.dataset["returnFocus"] === name,
  );

// The store tells before React changes the page: the control is still there.
useAppStore.subscribe((now, before) => {
  if (now.screen === before.screen) {
    return;
  }
  late = undefined;
  left.delete(before.screen);
  const active = document.activeElement;
  const name = active instanceof HTMLElement ? active.dataset["returnFocus"] : undefined;
  if (active instanceof HTMLElement && name !== undefined && now.back.includes(before.screen)) {
    left.set(before.screen, { name, index: all(name).indexOf(active) });
  }
  for (const screen of [...left.keys()]) {
    if (screen !== now.screen && !now.back.includes(screen)) {
      left.delete(screen);
    }
  }
});

// The user has gone on: the focus stays with them.
for (const gesture of ["keydown", "pointerdown"]) {
  document.addEventListener(
    gesture,
    () => {
      late = undefined;
    },
    true,
  );
}

/**
 * The control of the open screen that the user left it with, after «Back» (SPEC-11 §4.17). Only
 * once: whatever comes next has nothing to do with the way back.
 */
export function takeReturnFocus(): HTMLElement | null {
  const { screen } = useAppStore.getState();
  const place = left.get(screen);
  left.delete(screen);
  const control = place && all(place.name)[place.index];
  late = control ? undefined : place;
  return control ?? null;
}

/**
 * For a control that comes later than its screen, when a command has answered. The focus only
 * goes to it from the heading, where it has waited: the user may have gone on.
 */
export function takeLateFocus(): void {
  const control = late && all(late.name)[late.index];
  const active = document.activeElement;
  if (control && (active === document.body || active instanceof HTMLHeadingElement)) {
    late = undefined;
    control.focus();
  }
}
