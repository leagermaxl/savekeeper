import { queryOptions } from "@tanstack/react-query";

import { commands, type SettingsDto } from "../bindings";
import { queryClient } from "./queries";

/** AI servers at the usual addresses of this computer. */
export const serversQuery = queryOptions({
  queryKey: ["llm-servers"],
  queryFn: () => commands.findLlmServers(),
  gcTime: 0,
});

/**
 * The server at one address, `null` if it does not answer. What was known the last time is shown
 * again: a server on another computer is asked only when the user wants that.
 */
export function serverQuery(endpoint: string) {
  return queryOptions({
    queryKey: ["llm-server", endpoint],
    queryFn: () => commands.probeLlmServer(endpoint),
  });
}

/** Models worth trying, with hints. */
export const recommendedQuery = queryOptions({
  queryKey: ["llm-recommended"],
  queryFn: () => commands.getRecommendedModels(null),
  staleTime: "static",
});

/** Whether the data for the AI leave this computer. */
export function isExternal({ config, local_endpoint }: SettingsDto): boolean {
  const { mode } = config.llm;
  return mode === "cloud" || (mode === "local" && !local_endpoint.is_local);
}

/** Whether the AI of these settings answers; a result belongs to one server, model and key. */
export function connectionQuery({ config, api_key }: SettingsDto) {
  const { mode, local, cloud } = config.llm;
  const about =
    mode === "cloud" ? [cloud.model, api_key.kind] : [local.kind, local.endpoint, local.model];
  return queryOptions({
    queryKey: ["llm-connection", mode, ...about],
    queryFn: () => commands.llmHealthCheck(mode),
    gcTime: 0,
  });
}

/** Checks the AI of these settings now, instead of a check that is under way. */
export async function checkConnection(settings: SettingsDto): Promise<void> {
  const options = connectionQuery(settings);
  await queryClient.cancelQueries({ queryKey: options.queryKey });
  try {
    await queryClient.query({ ...options, staleTime: 0 });
  } catch {
    // Whoever shows the connection shows the error too.
  }
}

/** Number of the last choice of an AI server or a mode. */
let choice = 0;

/** Whatever was still on its way to be saved is not wanted any more. */
export function dropAttempts(): void {
  choice += 1;
}

/** Says later whether the user has chosen nothing else since now. */
export function watchChoices(): () => boolean {
  const seen = choice;
  return () => seen === choice;
}

/** What the AI of these settings would see. */
export function previewQuery({ config }: SettingsDto) {
  const { mode, local, allow_content_peek, allow_content_peek_cloud } = config.llm;
  return queryOptions({
    queryKey: ["llm-preview", mode, local.endpoint, allow_content_peek, allow_content_peek_cloud],
    queryFn: () => commands.llmPreview(mode),
    gcTime: 0,
  });
}
