import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { applyLanguage } from "../../i18n";
import { cmdError } from "../../test-backend";
import { Saved, SaveError, type Save } from "./save";

const save = (submittedAt: number, isSuccess = true) => ({ isSuccess, submittedAt }) as Save;
const said = () => screen.getByRole("status").textContent;

beforeEach(() => {
  applyLanguage("ru");
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

test("«Saved» goes away in two seconds, and every change has its own two", () => {
  const pass = (ms: number) => {
    act(() => {
      vi.advanceTimersByTime(ms);
    });
  };
  const { rerender } = render(<Saved save={save(0, false)} />);
  expect(said()).toBe("");
  rerender(<Saved save={save(1)} />);
  expect(said()).toBe("Сохранено");
  pass(1_500);
  rerender(<Saved save={save(2)} />);
  pass(1_999);
  expect(said()).toBe("Сохранено");
  pass(1);
  expect(said()).toBe("");
});

test("a value that was not saved and one that was refused", () => {
  const failed = { ...cmdError("config_save_failed"), args: { error: "Диск защищён от записи." } };
  const { rerender } = render(<SaveError error={failed} />);
  const alert = () => screen.getByRole("alert").textContent;
  expect(alert()).toBe("Не удалось сохранить: Диск защищён от записи.");
  rerender(<SaveError error={{ ...failed, journal_id: "action:1" }} />);
  expect(alert()).toBe("Не удалось сохранить: Диск защищён от записи. Подробнее");
  rerender(<SaveError error={cmdError("folder_not_allowed")} />);
  expect(alert()).toBe("Папку Windows и папку данных SaveKeeper добавить нельзя.");
  rerender(<SaveError error={null} />);
  expect(screen.queryByRole("alert")).toBeNull();
});
