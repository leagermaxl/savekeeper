import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import type { SelectionChange } from "../bindings";
import { DELAY_MS, SelectionQueue } from "./selection";

beforeEach(() => {
  vi.useFakeTimers();
});
/** Commands go one after another in the whole program: a test leaves none without an answer. */
const unanswered: ((error?: string) => void)[] = [];
afterEach(async () => {
  while (unanswered.length > 0) {
    unanswered.shift()?.();
    await vi.advanceTimersByTimeAsync(DELAY_MS);
  }
  vi.useRealTimers();
});

/** A backend that answers when the test says so. `a` is selected, `r` is recommended. */
function setup() {
  const sent: string[] = [];
  const answers: ((error?: string) => void)[] = [];
  const failures: string[] = [];
  const command = (text: string) => {
    sent.push(text);
    return new Promise((resolve, reject) => {
      const answer = (error?: string) => {
        if (error === undefined) {
          resolve(null);
        } else {
          reject(new Error(error));
        }
      };
      answers.push(answer);
      unanswered.push(answer);
    });
  };
  const queue = new SelectionQueue(
    ["a"],
    new Set(["r"]),
    {
      update: (changes: SelectionChange[]) =>
        command(changes.map(({ id, selected }) => (selected ? "+" : "-") + id).join(" ")),
      reset: () => command("reset"),
    },
    (selection) => {
      failures.push([...selection].sort().join(" "));
    },
  );
  const wait = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
  return {
    queue,
    sent,
    failures,
    wait,
    click: (...changes: string[]) => {
      queue.change(changes.map((it) => ({ id: it.slice(1), selected: it.startsWith("+") })));
    },
    answer: async (error?: string) => {
      answers.shift()?.(error);
      await wait();
    },
  };
}

describe("batches", () => {
  test("changes are sent together when there was no other for a while; the last one wins", async () => {
    const { sent, click, wait } = setup();
    click("+b");
    await wait(DELAY_MS - 1);
    click("+c", "-b");
    await wait(DELAY_MS - 1);
    expect(sent).toEqual([]);
    await wait(1);
    expect(sent).toEqual(["-b +c"]);
  });

  test("the next one waits for the answer, «Reset» too", async () => {
    const { queue, sent, click, wait, answer } = setup();
    click("+b");
    await wait(DELAY_MS);
    click("+c");
    queue.reset();
    click("+d");
    await wait(DELAY_MS);
    expect(sent).toEqual(["+b"]);
    await answer();
    expect(sent).toEqual(["+b", "+c"]);
    await answer();
    expect(sent.at(-1)).toBe("reset");
    await answer();
    expect(sent.at(-1)).toBe("+d");
  });

  test("a second click on one finding during the command is sent after it", async () => {
    const { sent, click, wait, answer } = setup();
    click("+b");
    await wait(DELAY_MS);
    click("-b");
    await wait(DELAY_MS);
    await answer();
    expect(sent).toEqual(["+b", "-b"]);
  });
});

describe("a command fails", () => {
  test("only its changes are taken back, newer clicks stay and are sent", async () => {
    const { sent, failures, click, wait, answer } = setup();
    click("+b", "-a");
    await wait(DELAY_MS);
    click("+c");
    await answer("disk");
    expect(failures).toEqual(["a c"]);
    await wait(DELAY_MS);
    expect(sent).toEqual(["+b -a", "+c"]);
    await answer("disk");
    expect(failures).toEqual(["a c", "a"]);
  });

  test("a newer click on the same finding stays as it is", async () => {
    const { failures, click, wait, answer } = setup();
    click("+b");
    await wait(DELAY_MS);
    click("-b", "+c");
    await answer("disk");
    expect(failures).toEqual(["a c"]);
  });

  test("«Reset»: what was selected before it comes back, with the clicks after it", async () => {
    const { queue, failures, click, wait, answer } = setup();
    click("+b");
    queue.reset();
    await wait();
    click("+c", "-r");
    await answer();
    await answer("disk");
    expect(failures).toEqual(["a b c"]);
  });

  test("a batch before «Reset» fails: «Reset» still counts", async () => {
    const { queue, sent, failures, click, wait, answer } = setup();
    click("+b");
    queue.reset();
    await wait();
    await answer("disk");
    expect(failures).toEqual(["r"]);
    expect(sent.at(-1)).toBe("reset");
  });
});

describe("leaving", () => {
  test("what is left is sent at once and waited for", async () => {
    const { queue, sent, click, wait, answer } = setup();
    expect(await queue.settled()).toBe(true);
    click("+b");
    const saved = vi.fn();
    void queue.settled().then(saved);
    await wait();
    expect(sent).toEqual(["+b"]);
    expect(saved).not.toHaveBeenCalled();
    await answer();
    expect(saved).toHaveBeenCalledWith(true);
  });

  test("it says when something was not saved", async () => {
    const { queue, click, wait, answer } = setup();
    click("+b");
    const saved = queue.settled();
    await wait();
    await answer("disk");
    expect(await saved).toBe(false);
  });

  test("another scan is open: nothing is sent to it, a late failure changes nothing", async () => {
    const { queue, sent, failures, click, wait, answer } = setup();
    click("+b");
    await wait(DELAY_MS);
    click("+c");
    const saved = queue.settled();
    queue.abandon();
    await answer("disk");
    await wait(DELAY_MS);
    await saved;
    expect(sent).toEqual(["+b"]);
    expect(failures).toEqual([]);
  });

  test("the first command of the next scan waits for the last one of the old", async () => {
    const old = setup();
    const next = setup();
    old.click("+b");
    await old.wait(DELAY_MS);
    old.queue.abandon();
    next.click("+c");
    await next.wait(DELAY_MS);
    expect(next.sent).toEqual([]);
    await old.answer();
    expect(next.sent).toEqual(["+c"]);
    await next.answer();
  });
});
