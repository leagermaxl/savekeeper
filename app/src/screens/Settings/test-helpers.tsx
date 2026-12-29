/** Helpers of the tests of the settings. */
import { act, fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";

import { App } from "../../App";
import type { SettingChange, SettingsDto, SettingsTab } from "../../bindings";
import { useAppStore } from "../../store/app";
import { backend, settings, settled, type Answers } from "../../test-backend";

export const button = (name: string | RegExp) =>
  screen.getByRole<HTMLButtonElement>("button", { name });
export const missing = (name: string | RegExp) => screen.queryByRole("button", { name }) === null;
export const press = (name: string | RegExp) => {
  fireEvent.click(button(name));
};
export const focused = () => document.activeElement;
export const alerts = () => screen.queryAllByRole("alert").map((it) => it.textContent);
/** What screen readers are told, without the empty places for it. */
export const statuses = () =>
  screen
    .queryAllByRole("status")
    .map((it) => it.textContent)
    .filter((it) => it !== "");
export const section = (name: string) => screen.getByRole("region", { name });

/** Changes the settings as Rust does, for the lists of the Search tab. */
export function changed(old: SettingsDto, { field, value }: SettingChange): SettingsDto {
  const { ui, scan, games, llm } = old.config;
  const line = typeof value === "string" ? value : "";
  const key = (path: string) => path.toLowerCase().replace(/\//g, "\\").replace(/\\$/, "");
  const same = (one: string, other: string) => key(one) === key(other);
  const add = (lines: string[]) => (lines.some((it) => same(it, line)) ? lines : [...lines, line]);
  const drop = (lines: string[]) => lines.filter((it) => it !== line);
  const patch = (config: Partial<SettingsDto["config"]>, more: Partial<SettingsDto> = {}) => ({
    ...old,
    ...more,
    config: { ...old.config, ...config },
  });
  const excluded = (globs: string[]) => ({
    excludes: globs.map((glob) => ({
      glob,
      folder: /[*?[]/.test(glob) ? null : glob,
      valid: !glob.includes("["),
    })),
  });
  const globs = old.excludes.map(({ glob }) => glob);
  switch (field) {
    case "language":
      return patch({ ui: { ...ui, language: value } });
    case "theme":
      return patch({ ui: { ...ui, theme: value } });
    case "add_extra_root":
      return patch({ scan: { ...scan, extra_roots: add(scan.extra_roots) } });
    case "remove_extra_root":
      return patch({ scan: { ...scan, extra_roots: drop(scan.extra_roots) } });
    case "restore_ignored":
      return patch({ scan: { ...scan, ignored_templates: drop(scan.ignored_templates) } });
    case "add_exclude_folder":
    case "add_exclude_glob":
      return patch({}, excluded(add(globs)));
    case "remove_exclude":
      return patch({}, excluded(drop(globs)));
    case "manifest_auto_update":
      return patch({ games: { ...games, auto_update: value } });
    case "llm_mode": {
      // Another receiver of the data has no consent.
      const external = value === "cloud" || (value === "local" && !old.local_endpoint.is_local);
      const confirm_cloud_each_scan =
        llm.confirm_cloud_each_scan || (value !== llm.mode && external);
      return patch({ llm: { ...llm, mode: value, confirm_cloud_each_scan } });
    }
    case "local_server": {
      const is_local = value.endpoint.includes("//127.0.0.1");
      const encrypted = value.endpoint.startsWith("https:");
      // Another receiver of the data has no consent.
      const confirm_cloud_each_scan = llm.confirm_cloud_each_scan || !is_local;
      return patch(
        { llm: { ...llm, local: { ...llm.local, ...value }, confirm_cloud_each_scan } },
        { local_endpoint: { is_local, encrypted } },
      );
    }
    case "local_model":
      return patch({ llm: { ...llm, local: { ...llm.local, model: value } } });
    case "cloud_model":
      return patch({ llm: { ...llm, cloud: { ...llm.cloud, model: value } } });
    case "confirm_cloud":
      return patch({ llm: { ...llm, confirm_cloud_each_scan: value } });
    case "content_peek":
      return patch({ llm: { ...llm, allow_content_peek: value } });
    case "content_peek_cloud": {
      const confirm_cloud_each_scan = llm.confirm_cloud_each_scan || value;
      return patch({ llm: { ...llm, allow_content_peek_cloud: value, confirm_cloud_each_scan } });
    }
    default:
      throw new Error(field);
  }
}

/** Opens a tab of the settings. `first` is what they are; every change is saved. */
export async function open(
  tab: SettingsTab,
  first: Partial<SettingsDto> = {},
  answers: Answers = {},
) {
  vi.spyOn(navigator, "language", "get").mockReturnValue("ru-RU");
  // jsdom has none.
  vi.stubGlobal("matchMedia", () => Object.assign(new EventTarget(), { matches: false }));
  let now = settings(first);
  const calls = backend({
    get_settings: () => now,
    change_setting: ({ change }: { change: SettingChange }) => {
      now = changed(now, change);
      return now;
    },
    ...answers,
  });
  render(<App />);
  act(() => {
    useAppStore.getState().openSettings(tab);
  });
  await settled();
  const sent = () =>
    calls
      .filter(([name]) => name === "change_setting")
      .map(([, args]) => (args as { change: SettingChange }).change);
  return { calls, sent };
}

/** Settings with these folders and patterns. */
export function lists(lines: {
  roots?: string[];
  excludes?: string[];
  ignored?: string[];
}): SettingsDto {
  const { roots = [], excludes = [], ignored = [] } = lines;
  const all: SettingChange[] = [
    ...roots.map((value) => ({ field: "add_extra_root", value }) as const),
    ...excludes.map((value) => ({ field: "add_exclude_glob", value }) as const),
  ];
  const result = all.reduce(changed, settings());
  const { config } = result;
  return { ...result, config: { ...config, scan: { ...config.scan, ignored_templates: ignored } } };
}
