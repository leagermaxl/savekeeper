import { normalize } from "../../lib/fuzzy";

/** Letters typed one after another within this time are one beginning. */
const PAUSE_MS = 1000;

/** Finds a row by the beginning of its title (SPEC-11 §4.10). */
export class TypeAhead {
  private typed = "";
  private typedAt = -Infinity;

  /**
   * Index of the row to go to after `letter`; -1 if there is none. `current` is the row with the
   * focus. The first letter, also typed again and again, looks behind it.
   */
  find(letter: string, count: number, current: number, title: (index: number) => string): number {
    const now = performance.now();
    this.typed = now - this.typedAt > PAUSE_MS ? "" : this.typed;
    this.typedAt = now;
    const added = this.typed + normalize(letter);
    const repeated = added === (added[0] ?? "").repeat(added.length);
    this.typed = added;
    const start = repeated ? (added[0] ?? "") : added;
    for (let step = repeated ? 1 : 0; step <= count; step += 1) {
      const index = (current + step) % count;
      if (title(index).startsWith(start)) {
        return index;
      }
    }
    return -1;
  }
}

/** Whether the key types a letter or a digit. */
export function isLetter({ key, ctrlKey, altKey, metaKey }: KeyboardEvent): boolean {
  return !ctrlKey && !altKey && !metaKey && /^[\p{L}\p{N}]$/u.test(key);
}

/** «/» or Ctrl+F: where these keys are, whatever the layout is. */
export function opensSearch(event: KeyboardEvent): boolean {
  const { key, code, ctrlKey, altKey, metaKey, shiftKey } = event;
  if (altKey || metaKey) {
    return false;
  }
  return ctrlKey
    ? !shiftKey && (key.toLowerCase() === "f" || code === "KeyF")
    : key === "/" || (code === "Slash" && !shiftKey);
}
