import { mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { showAfterPaint } from "./window";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("the window is shown in the frame after the first one", () => {
  const commands: string[] = [];
  mockIPC((command) => {
    commands.push(command);
  });
  showAfterPaint();
  expect(commands).toEqual([]);
  vi.advanceTimersToNextFrame();
  expect(commands).toEqual([]);
  vi.advanceTimersToNextFrame();
  expect(commands).toEqual(["show_window"]);
});

test("a refusal is only logged", async () => {
  const log = vi.spyOn(console, "error").mockReturnValue();
  mockIPC(() => {
    // eslint-disable-next-line @typescript-eslint/only-throw-error
    throw "show_window not allowed";
  });
  showAfterPaint();
  await vi.advanceTimersByTimeAsync(100);
  expect(log).toHaveBeenCalledWith("show_window not allowed");
});
