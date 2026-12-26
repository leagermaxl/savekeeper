import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import type { JournalDto, JournalScan } from "../../bindings";
import { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import {
  backend,
  changeJournal,
  cmdError,
  end,
  JOB,
  journal,
  send,
  settled,
  snapshot,
} from "../../test-backend";
import {
  button,
  drive,
  FAILED,
  failure,
  folders,
  open,
  place,
  plain,
  press,
  REPORT,
  title,
  titles,
} from "./test-helpers";

beforeEach(() => {
  applyLanguage("ru");
  // jsdom has no layout.
  Element.prototype.scrollIntoView = vi.fn();
});

describe("changes while the Journal is open", () => {
  test("new records come to their places, what is open stays, the focus too", async () => {
    const running: JournalScan = { kind: "running", job: JOB };
    const { change } = await open(journal(running, [folders]), { from: "scanning" });
    const details = button("Подробности: не удалось прочитать папки");
    fireEvent.click(details);
    details.focus();
    await change(journal(running, [drive, { ...folders, count: 20, details_total: 20 }]));
    expect(titles()).toEqual(["Диск не подключён", "Не удалось прочитать папки"]);
    expect(document.activeElement).toBe(details);
    expect(details.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText("и ещё 18")).toBeDefined();
    // It moves up over the focused one.
    await change(journal(running, [folders, drive]));
    expect(document.activeElement).toBe(details);
  });

  test("a scan that ends changes the title, «Back» leads to the results", async () => {
    backend({
      get_scan_progress: snapshot(),
      get_journal: () => (useAppStore.getState().activeJob ? running : journal(REPORT)),
    });
    const running = journal({ kind: "running", job: JOB }, [folders]);
    render(<App />);
    await settled();
    act(() => {
      useAppStore.getState().openJournal();
    });
    await settled();
    expect(plain(title().parentElement?.textContent)).toBe("ЖурналИдёт скан");
    await end("ok");
    await changeJournal(journal(REPORT));
    await settled();
    expect(plain(title().parentElement?.textContent)).toMatch(/^ЖурналСкан от/);
    expect(place()).toBe("results > journal");
  });

  test("a change during the reading is not lost", async () => {
    const answers: ((dto: JournalDto) => void)[] = [];
    backend({ get_journal: () => new Promise((resolve) => answers.push(resolve)) });
    render(<App />);
    await settled();
    expect(answers, "the numbers for the page").toHaveLength(1);
    act(() => {
      useAppStore.getState().openJournal();
    });
    expect(answers).toHaveLength(2);
    await changeJournal(journal(REPORT, [folders]));
    answers[1]?.(journal(REPORT));
    await vi.waitFor(() => {
      expect(answers).toHaveLength(3);
    });
    expect(screen.queryByText("Скан прошёл без проблем")).toBeNull();
    answers[2]?.(journal(REPORT, [folders]));
    expect(await screen.findByRole("heading", { level: 3 })).toBeDefined();
  });

  test("a screen reader hears only the number, at most every five seconds", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
    /** Lets the timers of React Query run; the clock goes on by some milliseconds. */
    const waitFor = async <T,>(work: Promise<T>): Promise<T> => {
      const state = { ended: false };
      const watched = work.finally(() => (state.ended = true));
      while (!state.ended) {
        await vi.advanceTimersByTimeAsync(1);
      }
      return watched;
    };
    const pass = (ms: number) => {
      act(() => {
        vi.advanceTimersByTime(ms);
      });
    };
    const spoken = () => screen.getByRole("status").textContent;
    try {
      const { change } = await waitFor(open(journal(REPORT, [failure])));
      expect(spoken()).toBe("Сообщений в журнале: 1");
      pass(6_000);
      await waitFor(change(journal(REPORT, [failure, folders])));
      pass(1);
      expect(spoken()).toBe("Сообщений в журнале: 15");
      await waitFor(change(journal(REPORT, [failure, folders, drive])));
      pass(4_000);
      expect(spoken()).toBe("Сообщений в журнале: 15");
      pass(1_000);
      expect(spoken()).toBe("Сообщений в журнале: 16");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("the numbers of the scan screen", () => {
  const link = () => screen.queryByRole("button", { name: /^Предупреждения/ });

  test("come with every change and lead to the Journal", async () => {
    backend({ get_scan_progress: snapshot() });
    render(<App />);
    await settled();
    expect(link()).toBeNull();
    await changeJournal({ scan_attention: 1200, backup_attention: 5 });
    expect(plain(link()?.textContent)).toBe("Предупреждения: 1 200 (показать)");
    expect(screen.getByRole("status").textContent).not.toContain("1");
    await changeJournal({ scan_attention: 0, backup_attention: 0 });
    expect(link()).toBeNull();
  });

  test("survive a reload of the page, but an old answer does not count", async () => {
    let answer: (dto: JournalDto) => void = () => undefined;
    const later = () => new Promise((resolve) => (answer = resolve));
    backend({ get_scan_progress: snapshot(), get_journal: later });
    const { unmount } = render(<App />);
    await settled();
    answer(journal(REPORT, [folders, drive]));
    await settled();
    expect(plain(link()?.textContent)).toBe("Предупреждения: 2 (показать)");
    unmount();

    render(<App />);
    await settled();
    await changeJournal({ scan_attention: 3, backup_attention: 0 });
    answer(journal(REPORT, [folders]));
    await settled();
    expect(plain(link()?.textContent)).toBe("Предупреждения: 3 (показать)");
  });

  test("a failed scan leads to the Journal", async () => {
    backend({ get_scan_progress: snapshot(), get_journal: journal(FAILED, [folders]) });
    render(<App />);
    await settled();
    await send(snapshot({ state: { kind: "failed", error: cmdError("scan_environment") } }));
    await end("error", cmdError("scan_environment"));
    press("Открыть журнал");
    await settled();
    expect(place()).toBe("scanning > journal");
    expect(screen.getByText(/^Скан не завершён:/)).toBeDefined();
    press("Назад");
    expect(title().textContent).toBe("Скан не завершён");
  });
});
