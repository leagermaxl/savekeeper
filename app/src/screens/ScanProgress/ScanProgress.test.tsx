import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, test, vi } from "vitest";

import { App } from "../../App";
import type { ScanOptionsDto, ScanProgressDto, ScanStageDto } from "../../bindings";
import i18n, { applyLanguage } from "../../i18n";
import { useAppStore } from "../../store/app";
import { useJobStore } from "../../store/job";
import { useScanChoice } from "../../store/scan-choice";
import { backend, cmdError, end, JOB, refuse, send, settled, snapshot } from "../../test-backend";
import { stageLabel } from "./stage-label";

const plain = (text: string | null | undefined) => (text ?? "").replace(/\s+/g, " ").trim();
const button = (name: string) => screen.getByRole("button", { name });
const press = (name: string) => {
  fireEvent.click(button(name));
};
const escape = () => fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
const title = () => screen.getByRole("heading", { level: 1 });
const spoken = () => screen.getByRole("status").textContent;
const steps = () => screen.queryAllByRole("listitem").map((it) => plain(it.textContent));
const place = () => useAppStore.getState().screen;

/** A stage; the numbers only for the ones that have them. */
function stage(name: ScanStageDto["stage"], more: Partial<ScanStageDto> = {}): ScanStageDto {
  return { stage: name, status: "pending", done: null, total: null, current: null, ...more };
}

/** Starts a scan from the start screen. */
async function scan(answers = {}, first: ScanProgressDto = snapshot()) {
  const calls = backend(answers);
  render(<App />);
  await settled();
  press("Начать сканирование");
  await settled();
  await send(first);
  return calls;
}

beforeEach(() => {
  applyLanguage("ru");
});

test.each([
  [{ rules: true }, "Программы"],
  [{ games: true }, "Игры"],
  [{ system: true }, "Настройки Windows"],
  [{ rules: true, games: true }, "Программы и игры"],
  [{ rules: true, system: true }, "Программы и настройки Windows"],
  [{ games: true, system: true }, "Игры и настройки Windows"],
  [{ rules: true, games: true, system: true }, "Программы, игры и настройки Windows"],
])("the first stage of %j", (on, label) => {
  const off = { rules: false, games: false, system: false, heuristics: true };
  expect(i18n.t(stageLabel("known", { ...off, ...on }))).toBe(label);
});

describe("stages", () => {
  test("what each one shows", async () => {
    const waiting = { stages: [stage("known", { status: "running" }), stage("folders")] };
    await scan({}, snapshot(waiting));
    expect(title().textContent).toBe("Идёт скан");
    expect(document.activeElement).toBe(title());
    expect(steps()).toEqual([
      "Программы, игры и настройки Windowsидёт",
      "Ваши файлы и неизвестные папкиждёт",
    ]);

    const current = "{HOME}\\Documents\\Work";
    const known = stage("known", { status: "done" });
    const folders = stage("folders", { status: "running", done: 318204, current });
    await send(snapshot({ stages: [known, folders], found: 412 }));
    expect(steps()[0]).toBe("Программы, игры и настройки Windowsготово");
    expect(steps()[1]).toContain("Проверено файлов и папок: 318 204");
    // One line; the whole path is in the hint.
    expect(screen.getByTitle(current).textContent).toBe(current);
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByText(/^Найдено: 412 · Прошло/)).toBeDefined();

    const done = { ...folders, status: "done" as const, current: null };
    const sizes = stage("sizes", { status: "running", done: 340, total: 1342, current });
    await send(snapshot({ stages: [known, done, sizes] }));
    expect(steps()[1]).toContain("Проверено файлов и папок: 318 204");
    const bar = screen.getByRole("progressbar", { name: "Подсчёт размеров" });
    expect(bar.getAttribute("aria-valuenow")).toBe("340");
    expect(bar.getAttribute("aria-valuemax")).toBe("1342");
    expect(steps()[2]).toContain("340 из 1 342");

    await send(snapshot({ stages: [stage("ai", { status: "skipped" })] }));
    expect(steps()).toEqual(["Анализ с помощью ИИПропущен"]);
  });

  test("a stage with nothing to do has no bar", async () => {
    await scan({}, snapshot({ stages: [stage("ai", { status: "running", done: 0, total: 0 })] }));
    expect(screen.queryByRole("progressbar")).toBeNull();
  });

  test("a slow step, the question about the cloud, the end", async () => {
    await scan({}, snapshot({ slow: true }));
    expect(steps()[0]).toContain("Этот шаг идёт дольше обычного. Скан продолжается.");
    await send(snapshot());
    expect(steps()[0]).not.toContain("дольше");

    const ai = stage("ai", { status: "running", done: 1, total: 5 });
    await send(snapshot({ state: { kind: "waiting_cloud" }, stages: [ai] }));
    expect(steps()[0]).toContain("Ждём вашего решения");
    await send(snapshot({ state: { kind: "finishing" }, stages: [stage("sizes")] }));
    expect(screen.getAllByText("Готовим результаты…")).toHaveLength(2);
    expect(button("Остановить")).toBeDefined();
  });

  test("a screen reader hears the steps, not the numbers and the folders", async () => {
    const heard = [""];
    await scan();
    const hear = () => {
      if (heard.at(-1) !== spoken()) {
        heard.push(spoken());
      }
    };
    hear();
    for (const done of [1, 2, 300]) {
      const folders = stage("folders", { status: "running", done, current: `D:\\${String(done)}` });
      await send(snapshot({ stages: [folders], found: done }));
      hear();
    }
    await send(snapshot({ stages: [stage("folders", { status: "running" })], slow: true }));
    hear();
    await send(snapshot({ state: { kind: "finishing" } }));
    hear();
    expect(heard).toEqual([
      "",
      "Программы, игры и настройки Windows",
      "Ваши файлы и неизвестные папки",
      "Ваши файлы и неизвестные папки. Этот шаг идёт дольше обычного. Скан продолжается.",
      "Готовим результаты…",
    ]);
  });
});

test("the time goes on between the snapshots, but not during the question", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "performance"] });
  try {
    await scan({}, snapshot({ elapsed_ms: 119_000 }));
    const pass = (ms: number) => {
      act(() => {
        vi.advanceTimersByTime(ms);
      });
    };
    const time = () => plain(screen.getByText(/Прошло/).textContent);
    expect(time()).toBe("Прошло 1 мин 59 с");
    pass(1_000);
    expect(time()).toBe("Прошло 2 мин 0 с");
    await send(snapshot({ elapsed_ms: 120_000, state: { kind: "waiting_cloud" } }));
    pass(10_000);
    expect(time()).toBe("Прошло 2 мин 0 с");
    await send(snapshot({ elapsed_ms: 120_000 }));
    pass(14_000);
    expect(time()).toBe("Прошло 2 мин 14 с");
  } finally {
    vi.useRealTimers();
  }
});

test("the time does not go back after a visit to the Journal", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "performance"] });
  try {
    await scan({}, snapshot({ elapsed_ms: 1_000 }));
    act(() => {
      vi.advanceTimersByTime(60_000);
    });
    const time = () => plain(screen.getByText(/Прошло/).textContent);
    expect(time()).toBe("Прошло 1 мин 1 с");
    act(() => {
      useAppStore.getState().openJournal();
    });
    act(() => {
      useAppStore.getState().goBack();
    });
    expect(time()).toBe("Прошло 1 мин 1 с");
  } finally {
    vi.useRealTimers();
  }
});

describe("«Stop»", () => {
  test("asks first; the scan goes on after «Keep scanning» and Esc", async () => {
    const calls = await scan();
    escape();
    expect(screen.queryByText(/^Остановить скан\?/)).toBeNull();
    for (const refusal of [() => { press("Продолжить скан"); }, escape]) {
      press("Остановить");
      expect(document.activeElement).toBe(button("Продолжить скан"));
      expect(screen.getByRole("group", { name: /Найденное не сохранится/ })).toBeDefined();
      refusal();
      expect(screen.queryByRole("group")).toBeNull();
      expect(document.activeElement).toBe(button("Остановить"));
    }
    expect(calls.some(([name]) => name === "cancel_job")).toBe(false);
    expect(place()).toBe("scanning");
  });

  test("after «Stop» the start screen comes back", async () => {
    const calls = await scan();
    press("Остановить");
    press("Остановить");
    expect(screen.queryAllByRole("button")).toEqual([]);
    expect(document.activeElement?.textContent).toBe("Останавливаем…");
    await settled();
    expect(calls).toContainEqual(["cancel_job", { job: JOB }]);
    await send(snapshot({ state: { kind: "stopping" } }));
    expect(spoken()).toBe("Останавливаем…");
    await end("cancelled");
    expect(place()).toBe("welcome");
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });

  test("a scan that ends before the answer opens the results", async () => {
    await scan();
    press("Остановить");
    await end("ok");
    expect(place()).toBe("results");
    expect(screen.queryByRole("group")).toBeNull();
  });

  test("a refusal gives the button back", async () => {
    await scan({ cancel_job: refuse("busy") });
    press("Остановить");
    press("Остановить");
    expect(await screen.findByRole("alert")).toBeDefined();
    expect(button("Остановить")).toBeDefined();
  });
});

test("a scan that ends while the Journal is open leaves the user there", async () => {
  await scan();
  act(() => {
    useAppStore.getState().openJournal();
  });
  await end("ok");
  expect(useAppStore.getState()).toMatchObject({ screen: "journal", back: ["results"] });
});

describe("a failed scan", () => {
  const failed = snapshot({
    state: { kind: "failed", error: cmdError("scan_environment") },
    stages: [stage("known", { status: "done" }), stage("folders", { status: "running" })],
  });

  test("shows the reason and starts again with the same options", async () => {
    const calls = await scan();
    await send(failed);
    await end("error", cmdError("scan_environment"));
    expect(title().textContent).toBe("Скан не завершён");
    expect(document.activeElement).toBe(title());
    expect(spoken()).toBe("Скан не завершён. Не удалось определить папки Windows.");
    expect(steps()).toEqual(["Программы, игры и настройки Windowsготово"]);
    expect(useAppStore.getState().activeJob).toBeUndefined();

    // The choice for the next scan has nothing to do with this one.
    press("Повторить");
    await settled();
    const sent = calls.filter(([name]) => name === "start_scan").map(([, args]) => args);
    expect(sent).toHaveLength(2);
    expect(sent[1]).toEqual(sent[0]);
  });

  test("a new scan replaces the error", async () => {
    let job = JOB;
    await scan({ start_scan: () => job });
    await end("error", cmdError("scan_internal"));
    // Rust had no time for a snapshot of the failure.
    expect(screen.getByText("Внутренняя ошибка программы.")).toBeDefined();
    job = "2";
    press("Повторить");
    await settled();
    expect(title().textContent).toBe("Идёт скан");
    await send(snapshot({ job }));
    expect(steps()).toHaveLength(3);
  });

  test("leads back to the start", async () => {
    await scan();
    await end("error", cmdError("scan_internal"));
    press("На стартовый экран");
    expect(place()).toBe("welcome");
  });

  test("a scan that fails before `start_scan` answers is not lost", async () => {
    let answer: (job: string) => void = () => undefined;
    backend({ start_scan: () => new Promise((resolve) => (answer = resolve)) });
    render(<App />);
    await settled();
    press("Начать сканирование");
    await settled();
    await send(snapshot());
    await end("error", cmdError("scan_environment"));
    expect(place()).toBe("welcome");
    answer(JOB);
    await settled();
    expect(title().textContent).toBe("Скан не завершён");
    expect(useAppStore.getState().activeJob).toBeUndefined();
  });
});

describe("a page that has been reloaded", () => {
  test("shows the running scan with the same numbers", async () => {
    const folders = stage("folders", { status: "running", done: 5 });
    backend({ get_scan_progress: snapshot({ stages: [folders], found: 7 }) });
    render(<App />);
    await settled();
    expect(place()).toBe("scanning");
    expect(steps()[0]).toContain("Проверено файлов и папок: 5");
    expect(screen.getByText(/^Найдено: 7/)).toBeDefined();
    await end("ok");
    expect(place()).toBe("results");
  });

  describe("a scan that ends before the answer", () => {
    /** The page has subscribed, but `get_scan_progress` has not answered yet. */
    async function reload() {
      let answer: (progress: ScanProgressDto | null) => void = () => undefined;
      backend({ get_scan_progress: () => new Promise((resolve) => (answer = resolve)) });
      useScanChoice.getState().setCollector("games", false);
      render(<App />);
      await settled();
      return async (progress: ScanProgressDto | null) => {
        answer(progress);
        await settled();
      };
    }
    const error = cmdError("scan_environment");
    const stages = [stage("known", { status: "done" }), stage("folders", { status: "running" })];

    test.each([
      ["running", snapshot({ stages })],
      ["failed", snapshot({ stages, state: { kind: "failed", error } })],
    ])("with an error, the answer is a %s scan", async (_, progress) => {
      const answer = await reload();
      await end("error", error);
      await answer(progress);
      expect(title().textContent).toBe("Скан не завершён");
      expect(screen.getAllByText(/Не удалось определить папки Windows/)).toHaveLength(2);
      expect(steps()).toEqual(["Программы, игры и настройки Windowsготово"]);
      expect(useAppStore.getState().activeJob).toBeUndefined();
      expect(useScanChoice.getState().collectors.games).toBe(false);
    });

    test("with results", async () => {
      const answer = await reload();
      await end("ok");
      await answer(snapshot({ stages }));
      expect(useAppStore.getState()).toMatchObject({ screen: "results", activeJob: undefined });
      expect(useScanChoice.getState().collectors.games).toBe(true);
    });

    test("with results, known only from a snapshot", async () => {
      const answer = await reload();
      await send(snapshot({ stages }));
      await end("ok");
      await answer(null);
      expect(place()).toBe("results");
    });

    test("with results, before any snapshot", async () => {
      const answer = await reload();
      await end("ok");
      // Not the scan: neither says nor hides anything.
      await end("cancelled", null, { job: "2", kind: "manifest" });
      expect(place()).toBe("welcome");
      await answer(null);
      expect(useAppStore.getState()).toMatchObject({ screen: "results", activeJob: undefined });
      expect(useScanChoice.getState().collectors.games).toBe(true);
    });

    test.each(["backup", "add_folder", "manifest"] as const)(
      "the end of another job (%s) says nothing about a scan",
      async (kind) => {
        const answer = await reload();
        await end("ok", null, { kind });
        await answer(null);
        expect(place()).toBe("welcome");
        expect(useScanChoice.getState().collectors.games).toBe(false);
      },
    );
  });

  test("shows a failed scan; its options may be known", async () => {
    const options: ScanOptionsDto = {
      drives: ["C"],
      collectors: { rules: true, games: true, system: true, heuristics: true },
      llm: "off",
    };
    const error = cmdError("scan_internal");
    const calls = backend({
      get_scan_progress: snapshot({ job: "1", state: { kind: "failed", error } }),
    });
    render(<App />);
    await settled();
    expect(title().textContent).toBe("Скан не завершён");
    expect(screen.queryByRole("button", { name: "Повторить" })).toBeNull();
    act(() => {
      useScanChoice.setState({ lastOptions: options });
    });
    press("Повторить");
    await settled();
    expect(calls).toContainEqual(["start_scan", { opts: options }]);
  });
});

test("of two snapshots of a scan the later one counts", () => {
  const { takeProgress, begin, finish } = useJobStore.getState();
  const found = () => useJobStore.getState().scan?.progress.found;
  begin(JOB);
  takeProgress(snapshot({ elapsed_ms: 200, found: 2 }));
  takeProgress(snapshot({ elapsed_ms: 100, found: 1 }));
  expect(found()).toBe(2);
  takeProgress(snapshot({ elapsed_ms: 200, found: 3 }));
  expect(found()).toBe(3);
  finish({ job: JOB, kind: "scan", outcome: "ok", error: null });
  // The answer to a question asked before the end.
  useJobStore.getState().restore(snapshot({ elapsed_ms: 300 }));
  takeProgress(snapshot({ elapsed_ms: 300 }));
  expect(useJobStore.getState().scan).toBeUndefined();
  expect(place()).toBe("results");
});
