import type { FindingId, SelectionChange } from "../bindings";

/** Changes are sent when there was no other one for this long (SPEC-11 §4.6). */
export const DELAY_MS = 150;

type Changes = Map<FindingId, boolean>;

/** What the user has done and the backend has not confirmed yet; `null` is «Reset». */
type Step = Changes | null;

/** The last command about the selection, of whatever scan: Rust gets them one after another. */
let last: Promise<unknown> = Promise.resolve();

export interface SelectionCommands {
  update: (changes: SelectionChange[]) => Promise<unknown>;
  reset: () => Promise<unknown>;
}

/**
 * Brings the changes of the selection of one scan to the backend, in their order and one command
 * at a time. The page shows them at once; if a command fails, only what it had is taken back.
 */
export class SelectionQueue {
  private readonly confirmed: Set<FindingId>;
  private steps: Step[] = [];
  /** The first of `steps` is on its way. */
  private sending = false;
  /** The last of `steps` may still grow. */
  private timer: ReturnType<typeof setTimeout> | undefined;
  private waiting: { done: (saved: boolean) => void; saved: boolean }[] = [];
  private abandoned = false;

  constructor(
    confirmed: Iterable<FindingId>,
    private readonly recommended: ReadonlySet<FindingId>,
    private readonly commands: SelectionCommands,
    /** A command has failed: what is selected now. */
    private readonly onFail: (selection: Set<FindingId>, error: unknown) => void,
  ) {
    this.confirmed = new Set(confirmed);
  }

  change(changes: SelectionChange[]): void {
    let step = this.steps.at(-1);
    if (!step || (this.sending && this.steps.length === 1)) {
      step = new Map();
      this.steps.push(step);
    }
    for (const { id, selected } of changes) {
      step.set(id, selected);
    }
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = undefined;
      this.next();
    }, DELAY_MS);
  }

  /** Back to what the program recommends, after everything that was changed before. */
  reset(): void {
    this.steps.push(null);
    this.sendNow();
  }

  /** Sends what is left without a delay; whether all of it is saved. */
  settled(): Promise<boolean> {
    if (this.steps.length === 0) {
      return Promise.resolve(true);
    }
    const saved = new Promise<boolean>((done) => {
      this.waiting.push({ done, saved: true });
    });
    this.sendNow();
    return saved;
  }

  /**
   * Another scan is open now. What is left is not sent: the ids of the same findings are the same
   * in every scan, it would change the new selection.
   */
  abandon(): void {
    this.abandoned = true;
    this.steps = [];
    clearTimeout(this.timer);
    this.timer = undefined;
    this.tellWaiting();
  }

  private sendNow(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.next();
  }

  private next(): void {
    const [step] = this.steps;
    // Only the last step can still grow, the others wait for nothing but their turn.
    const complete = this.timer === undefined || this.steps.length > 1;
    if (step !== undefined && !this.sending && complete) {
      this.sending = true;
      void this.send(step);
    }
  }

  private async send(step: Step): Promise<void> {
    let failure: { error: unknown } | undefined;
    try {
      const { update, reset } = this.commands;
      const answer = last.then(() => {
        if (this.abandoned) {
          return;
        }
        return step
          ? update([...step].map(([id, selected]) => ({ id, selected })))
          : reset();
      });
      last = answer.catch(() => undefined);
      await answer;
    } catch (error) {
      failure = { error };
    }
    this.sending = false;
    if (this.abandoned) {
      return;
    }
    this.steps.shift();
    if (failure) {
      for (const it of this.waiting) {
        it.saved = false;
      }
      // Newer clicks stay: they are the steps that are left.
      const selection = new Set(this.confirmed);
      this.steps.forEach((it) => {
        this.apply(it, selection);
      });
      this.onFail(selection, failure.error);
    } else {
      this.apply(step, this.confirmed);
    }
    if (this.steps.length === 0) {
      this.tellWaiting();
    }
    this.next();
  }

  private apply(step: Step, selection: Set<FindingId>): void {
    if (step) {
      for (const [id, selected] of step) {
        if (selected) {
          selection.add(id);
        } else {
          selection.delete(id);
        }
      }
      return;
    }
    selection.clear();
    for (const id of this.recommended) {
      selection.add(id);
    }
  }

  private tellWaiting(): void {
    const waiting = this.waiting;
    this.waiting = [];
    for (const { done, saved } of waiting) {
      done(saved);
    }
  }
}
