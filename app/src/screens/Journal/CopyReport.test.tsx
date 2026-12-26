import { act, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

import { applyLanguage } from "../../i18n";
import {
  journal,
  settled,
} from "../../test-backend";
import {
  button,
  cache,
  drive,
  escape,
  failure,
  folders,
  open,
  place,
  press,
  REPORT,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  // jsdom has no layout.
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the text for a bug report", () => {
  const COPY = "Скопировать для отчёта об ошибке…";
  const field = () => screen.getByRole<HTMLTextAreaElement>("textbox");
  const clipboard = (writeText: (text: string) => Promise<void>) => {
    vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard: { writeText } }));
  };

  test("what is shown is copied, and only on request", async () => {
    const copied: string[] = [];
    clipboard((text) => {
      copied.push(text);
      return Promise.resolve();
    });
    const { change } = await open(journal(REPORT, [folders, cache]));
    press(COPY);
    await settled();
    expect(copied).toEqual([]);
    expect(document.activeElement).toBe(field());
    expect(field().readOnly).toBe(true);
    const text = field().value;
    // Also the section that is closed.
    expect(text).toContain("[minor] cache_reset, scan, 1");
    expect(screen.getByText(/^В тексте есть названия папок/)).toBeDefined();

    // It is a copy of that moment.
    await change(journal(REPORT, [drive]));
    expect(field().value).toBe(text);
    press("Скопировать");
    await settled();
    expect(copied).toEqual([text]);
    expect(screen.getByText("Скопировано").getAttribute("role")).toBe("status");
  });

  test("the clipboard is busy: the text is selected", async () => {
    clipboard(() => Promise.reject(new Error("busy")));
    await open(journal(REPORT, [folders]));
    press(COPY);
    await settled();
    press("Скопировать");
    await settled();
    expect(screen.getByText("Не удалось скопировать. Выделите текст и нажмите Ctrl+C")).toBeDefined();
    const { selectionStart, selectionEnd, value } = field();
    expect([selectionStart, selectionEnd]).toEqual([0, value.length]);
    expect(document.activeElement).toBe(field());
  });

  test("Esc closes only the text", async () => {
    await open(journal(REPORT, [folders]));
    for (const close of [escape, () => { press("Закрыть"); }]) {
      press(COPY);
      await settled();
      close();
      expect(screen.queryByRole("textbox")).toBeNull();
      expect(document.activeElement).toBe(button(COPY));
      expect(place()).toBe("results > journal");
    }
    escape();
    expect(place()).toBe("results");
  });

  test("does not depend on the language", async () => {
    await open(journal(REPORT, [folders, failure]));
    press(COPY);
    await settled();
    const ru = field().value;
    press("Закрыть");
    act(() => {
      applyLanguage("en");
    });
    press("Copy for a bug report…");
    await settled();
    expect(field().value).toBe(ru);
    expect(ru).toMatch(/^[\x20-\x7e\n]+$/);
  });
});
