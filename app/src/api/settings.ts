import { useMutation } from "@tanstack/react-query";

import { commands, type SettingChange, type SettingsDto } from "../bindings";
import { applyLanguage } from "../i18n";
import { applyTheme } from "../lib/theme";
import { useManifestStore } from "../store/manifest";
import { useScanChoice } from "../store/scan-choice";
import { whenListening } from "./events";
import { dropAttempts } from "./llm";
import { configQuery, queryClient, settingsQuery, startInfoQuery } from "./queries";

/** Number of changes that have been answered. */
let answered = 0;

/** Saves one change and shows what the settings are now. Returns what they were right after it. */
async function changeSetting(change: SettingChange): Promise<SettingsDto> {
  if (change.field === "llm_mode") {
    // An address that is still being asked must not be saved after this.
    dropAttempts();
  }
  let seen = answered;
  const answer = await commands.changeSetting(change);
  answered += 1;
  seen += 1;
  if (change.field === "llm_mode") {
    // The start screen has the new one too (SPEC-11 §4.16).
    useScanChoice.setState({ llm: undefined });
  }
  await dropAnswers();
  // Another change was answered meanwhile: this answer may not have it yet.
  let settings = answer;
  while (seen !== answered) {
    seen = answered;
    try {
      settings = await commands.getSettings();
    } catch {
      // The change itself is saved. What is shown now is newer than the answer.
      return answer;
    }
  }
  show(settings);
  return answer;
}

/** An answer that is on its way may be older than the last change. */
async function dropAnswers(): Promise<void> {
  await Promise.all(
    [settingsQuery, configQuery, startInfoQuery].map(({ queryKey }) =>
      queryClient.cancelQueries({ queryKey }),
    ),
  );
}

/** Reads the settings after a change that has not answered with them. */
async function reload(): Promise<SettingsDto> {
  answered += 1;
  for (;;) {
    const seen = answered;
    await dropAnswers();
    const settings = await commands.getSettings();
    if (seen === answered) {
      show(settings);
      return settings;
    }
  }
}

/**
 * Keeps the key of the cloud AI in Windows. Not a mutation of React Query: that would keep the
 * key in its cache (SPEC-11 §4.8).
 */
export async function saveApiKey(key: string): Promise<SettingsDto> {
  try {
    await commands.setLlmApiKey(key);
  } catch (error) {
    // The place of the key may be another one already.
    await reload().catch(() => undefined);
    throw error;
  }
  return reload();
}

/** Removes that key. */
export async function clearApiKey(): Promise<SettingsDto> {
  await commands.clearLlmApiKey();
  return reload();
}

function show(settings: SettingsDto): void {
  const { config, api_key } = settings;
  queryClient.setQueryData(settingsQuery.queryKey, settings);
  queryClient.setQueryData(configQuery.queryKey, config);
  queryClient.setQueryData(
    startInfoQuery.queryKey,
    (info) =>
      info && {
        ...info,
        extra_roots: config.scan.extra_roots.length,
        cloud_key: api_key.kind !== "none",
      },
  );
  applyLanguage(config.ui.language);
  applyTheme(config.ui.theme);
}

/**
 * Changes of one queue wait for each other. A new extra folder has a queue of its own: it may be
 * on a computer that does not answer, and nothing else should wait for that.
 */
export type Queue = "settings" | "extra-root";

/**
 * Changes settings, one after another in the order of the clicks: the last one wins, not the
 * slowest one.
 */
export function useChangeSetting(queue: Queue = "settings") {
  return useMutation({ mutationFn: changeSetting, scope: { id: queue } });
}

/** Starts an update of the game database. */
export async function updateManifest(): Promise<void> {
  await whenListening();
  const { ask, begin } = useManifestStore.getState();
  ask();
  begin(await commands.updateManifest());
}
