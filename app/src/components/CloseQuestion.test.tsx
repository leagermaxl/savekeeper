import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../App";
import { applyLanguage } from "../i18n";
import { useAppStore } from "../store/app";
import {
  type Answers,
  askCloud,
  backend,
  cmdError,
  end,
  pressCross,
  refuse,
  send,
  settled,
  snapshot,
} from "../test-backend";

const button = (name: string) => screen.getByRole("button", { name });
const press = async (name: string) => {
  fireEvent.click(button(name));
  await settled();
};
const dialog = () => screen.queryByRole("alertdialog");
const count = (calls: [string, unknown][], command: string) =>
  calls.filter(([name]) => name === command).length;

/** A running scan. */
async function scan(answers: Answers = {}) {
  const calls = backend(answers);
  render(<App />);
  await settled();
  await press("Начать сканирование");
  await send(snapshot());
  return calls;
}

beforeEach(() => {
  applyLanguage("ru");
});

describe("the question about closing the window", () => {
  test("the safe answer has the focus, Esc means the same", async () => {
    const calls = await scan();
    button("Остановить").focus();
    for (const answer of [
      () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" }),
      () => fireEvent.click(button("Продолжить скан")),
    ]) {
      await pressCross("scan");
      await settled();
      expect(dialog()?.textContent).toMatch(/^Закрыть программу и остановить скан\?/);
      expect(document.activeElement).toBe(button("Продолжить скан"));
      answer();
      await settled();
      expect(dialog()).toBeNull();
      expect(document.activeElement).toBe(button("Остановить"));
    }
    expect(useAppStore.getState().screen).toBe("scanning");
    expect(count(calls, "close_request_shown")).toBe(2);
    expect(count(calls, "confirm_close")).toBe(0);
    expect(count(calls, "cancel_job")).toBe(0);
  });

  test("a click outside is not an answer", async () => {
    await scan();
    await pressCross("scan");
    await settled();
    fireEvent.pointerDown(document.body);
    fireEvent.click(document.body);
    await settled();
    expect(dialog()).not.toBeNull();
  });

  test("the cross once more: Rust hears that the page is alive, the question is one", async () => {
    const calls = await scan();
    await pressCross("scan");
    await pressCross("scan");
    await settled();
    expect(screen.getAllByRole("alertdialog")).toHaveLength(1);
    expect(count(calls, "close_request_shown")).toBe(2);
  });

  test("«Stop and close» is sent to Rust", async () => {
    const calls = await scan();
    await pressCross("scan");
    await press("Остановить и закрыть");
    expect(count(calls, "confirm_close")).toBe(1);
  });

  test("after «Stop and close» there is no way back, unless it fails", async () => {
    let fail: () => void = () => undefined;
    const calls = await scan({
      confirm_close: () =>
        new Promise((_, reject) => {
          fail = () => {
            // The backend rejects with this object, not with an Error.
            // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
            reject(cmdError("internal"));
          };
        }),
    });
    const escape = async () => {
      fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
      await settled();
    };
    for (const goOn of [escape, () => press("Продолжить скан")]) {
      await pressCross("scan");
      await press("Остановить и закрыть");
      await escape();
      await press("Продолжить скан");
      await press("Остановить и закрыть");
      expect(dialog()).not.toBeNull();
      expect(button("Продолжить скан").getAttribute("aria-disabled")).toBe("true");

      fail();
      await settled();
      expect(screen.getByRole("alert")).toBeDefined();
      expect(button("Продолжить скан").getAttribute("aria-disabled")).toBe("false");
      await goOn();
      expect(dialog()).toBeNull();
    }
    expect(count(calls, "confirm_close")).toBe(2);
  });

  test("a refusal is shown, the question stays", async () => {
    await scan({ confirm_close: refuse("internal") });
    await pressCross("scan");
    await press("Остановить и закрыть");
    expect(screen.getByRole("alert")).toBeDefined();
    expect(dialog()).not.toBeNull();
  });

  test("the scan ends first: the results open without the question", async () => {
    await scan();
    await pressCross("scan");
    await end("ok");
    await settled();
    expect(dialog()).toBeNull();
    expect(useAppStore.getState().screen).toBe("results");
  });

  test("the end of another job changes nothing", async () => {
    await scan();
    await pressCross("scan");
    await end("ok", null, { job: "2", kind: "manifest" });
    expect(dialog()).not.toBeNull();
  });

  test("over the question about the cloud: the safe answer leads back to it", async () => {
    // jsdom has none.
    vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
    const calls = await scan();
    await askCloud();
    await settled();
    await pressCross("scan");
    await settled();
    expect(document.activeElement).toBe(button("Продолжить скан"));
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await settled();
    expect(dialog()).toBeNull();
    expect(screen.queryByRole("dialog")).not.toBeNull();
    expect(document.activeElement).toBe(button("Не отправлять"));
    expect(count(calls, "answer_cloud_confirmation")).toBe(0);
    vi.unstubAllGlobals();
  });

  test("a backup has its own words", async () => {
    backend();
    render(<App />);
    await settled();
    await pressCross("backup");
    await settled();
    expect(dialog()?.textContent).toMatch(/^Закрыть программу и остановить бэкап\?/);
    expect(document.activeElement).toBe(button("Продолжить бэкап"));
  });
});

test("the taskbar forgets the error of a scan when the user leaves it", async () => {
  const calls = await scan();
  await end("error", cmdError("scan_internal"));
  expect(count(calls, "clear_taskbar_error")).toBe(0);
  await press("На стартовый экран");
  expect(count(calls, "clear_taskbar_error")).toBe(1);
});
