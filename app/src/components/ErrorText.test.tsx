import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test } from "vitest";

import { applyLanguage } from "../i18n";
import { useAppStore } from "../store/app";
import { cmdError } from "../test-backend";
import { ErrorText } from "./ErrorText";

const DETAILS = "Подробнее";
const recorded = { ...cmdError("busy"), journal_id: "action:1" };
const link = () => screen.queryByRole("button", { name: DETAILS });

beforeEach(() => {
  applyLanguage("ru");
});

test("«Details» opens the record of the error, and «Back» returns", () => {
  render(<ErrorText error={recorded} />);
  fireEvent.click(screen.getByRole("button", { name: DETAILS }));
  const { screen: place, back, journalRecord, goBack } = useAppStore.getState();
  expect([place, back, journalRecord]).toEqual(["journal", ["welcome"], "action:1"]);
  goBack();
  expect(useAppStore.getState().screen).toBe("welcome");
});

test("the link stays with another text", () => {
  render(<ErrorText error={recorded} text="Не вышло." />);
  expect(screen.getByRole("alert").textContent).toBe("Не вышло. Подробнее");
});

test("no link in the Journal itself", () => {
  useAppStore.getState().openJournal();
  render(<ErrorText error={recorded} />);
  expect(link()).toBeNull();
});

test("no link without a record and in a dialog", () => {
  const { rerender } = render(<ErrorText error={cmdError("busy")} />);
  expect(link()).toBeNull();
  rerender(<ErrorText error="text" />);
  expect(screen.getByRole("alert").textContent).toBe("text");
  expect(link()).toBeNull();
  rerender(<ErrorText error={recorded} inDialog />);
  expect(link()).toBeNull();
});
