import { useQuery } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  checkConnection,
  connectionQuery,
  dropAttempts,
  isExternal,
  recommendedQuery,
  serverQuery,
  serversQuery,
  watchChoices,
} from "../../../api/llm";
import { queryClient, settingsQuery } from "../../../api/queries";
import { useChangeSetting } from "../../../api/settings";
import { commands, type LlmServerDto } from "../../../bindings";
import type { TabProps } from "..";
import { Saved, SaveError, useChoice } from "../save";
import { Connection } from "./Connection";
import { SelectOther, type Option } from "./SelectOther";
import { Destination } from "./Sending";

interface Props extends TabProps {
  /** «Ask before sending» is on. */
  asks: boolean;
}

type Address = Pick<LlmServerDto, "kind" | "endpoint">;

/** The same address may be written with and without `/` at the end. */
const key = (endpoint: string) => endpoint.trim().replace(/\/+$/, "").toLowerCase();

/** An AI server on this computer or at another address. */
export function Local({ settings, readOnly, asks }: Props) {
  const { t } = useTranslation();
  const { kind, endpoint } = settings.config.llm.local;
  const external = isExternal(settings);
  const [entering, setEntering] = useState(false);

  const servers = useQuery(serversQuery);
  const others = servers.data ?? [];
  const found = others.find((it) => key(it.endpoint) === key(endpoint));
  const probe = useQuery({
    ...serverQuery(endpoint),
    // Another computer is asked only when the user wants that.
    enabled: !external && servers.isSuccess && !servers.isFetching && !found,
  });
  const server = found ?? probe.data;
  // On another computer that is a part of the check.
  useKind(external ? undefined : server, settings.config.llm.local, readOnly);

  const change = useChangeSetting();
  const { value, choose, save } = useChoice<Address>({ kind, endpoint }, (it) => ({
    field: "local_server",
    value: it,
  }));
  const correct = useChangeSetting();
  /** Another server is wanted: an error about the last one says nothing any more. */
  const forgetErrors = () => {
    correct.reset();
    if (save.isError) {
      save.reset();
    }
  };
  /** The settings after everything that has happened during an `await`. */
  const latest = () => queryClient.getQueryData(settingsQuery.queryKey) ?? settings;
  /**
   * Finds out what is at the address and saves it, unless the user has withdrawn it meanwhile or
   * has chosen something else. Going to another tab or screen does not withdraw it.
   */
  const enter = async (typed: string) => {
    dropAttempts();
    forgetErrors();
    const wanted = watchChoices();
    const answered = await commands.probeLlmServer(typed);
    if (!wanted()) {
      return settings;
    }
    // A check of the old address must not bring it back.
    dropAttempts();
    const stays = watchChoices();
    const now = await change.mutateAsync({
      field: "local_server",
      value: { kind: answered?.kind ?? kind, endpoint: typed },
    });
    queryClient.setQueryData(serverQuery(now.config.llm.local.endpoint).queryKey, answered);
    const shown = latest();
    const { mode, local } = shown.config.llm;
    const same = mode === "local" && local.endpoint === now.config.llm.local.endpoint;
    // One on this computer is checked by itself.
    if (stays() && same && isExternal(shown)) {
      void checkConnection(shown);
    }
    return now;
  };

  /** First what the server is: a check with a wrong kind says nothing about it. */
  const checkExternal = async () => {
    const stays = watchChoices();
    const { data: answered } = await probe.refetch();
    if (stays() && answered && answered.kind !== kind && !readOnly) {
      try {
        const value = { kind: answered.kind, endpoint };
        await correct.mutateAsync({ field: "local_server", value });
      } catch {
        // The error is shown below the list. The check itself is still wanted.
      }
    }
    if (stays()) {
      await checkConnection(latest());
    }
  };
  const check = () => {
    if (external) {
      void checkExternal();
      return;
    }
    void servers.refetch();
    if (!found) {
      void probe.refetch();
    }
    void checkConnection(settings);
  };
  const searching = servers.isFetching || probe.isFetching;
  const nothing = !external && !searching && others.length === 0 && probe.data === null;
  const options = [
    ...(found ? [] : [option(t, { kind, endpoint }, !probe.isFetching && probe.data === null)]),
    ...others.map((it) => option(t, it, false)),
  ];
  return (
    <>
      <div className="flex flex-col gap-3">
        <SelectOther
          label={t("screen.settings.ai.server")}
          value={found && value.endpoint === endpoint ? found.endpoint : value.endpoint}
          options={options}
          disabled={readOnly}
          onSelect={(chosen) => {
            const known = others.find((it) => it.endpoint === chosen);
            if (known) {
              dropAttempts();
              forgetErrors();
              choose({ kind: known.kind, endpoint: known.endpoint });
            }
          }}
          other={{
            option: t("screen.settings.ai.other_address"),
            field: t("screen.settings.ai.address"),
            open: entering,
            onOpen: setEntering,
            onEnter: enter,
            onCancel: dropAttempts,
            pending: t("screen.welcome.ai.checking"),
          }}
        >
          <Saved save={save} />
        </SelectOther>
        <SaveError error={save.error ?? correct.error} />
        <p role="status" className="empty:hidden">
          {servers.isFetching && t("screen.settings.ai.searching")}
          {nothing && t("screen.settings.ai.nothing_found")}
        </p>
        {!entering && <Destination settings={settings} asks={asks} />}
      </div>
      <div className="flex flex-col gap-3">
        <Models settings={settings} readOnly={readOnly} server={server ?? undefined} />
        <Connection settings={settings} busy={probe.isFetching} onCheck={check} />
      </div>
    </>
  );
}

/** Saves what the server at the saved address really is, once it has answered. */
function useKind(server: LlmServerDto | null | undefined, saved: Address, readOnly: boolean) {
  const { mutate } = useChangeSetting();
  const { kind, endpoint } = saved;
  const real = server?.kind;
  useEffect(() => {
    if (real !== undefined && real !== kind && !readOnly) {
      mutate({ field: "local_server", value: { kind: real, endpoint } });
    }
  }, [real, kind, endpoint, readOnly, mutate]);
}

function option(t: TFunction, { kind, endpoint }: Address, silent: boolean): Option {
  const address = endpoint.replace(/^http:\/\//i, "").replace(/\/+$/, "");
  const name = `${t(`llm.provider.${kind}`)}, ${address}`;
  return {
    value: endpoint,
    text: silent ? `${name} · ${t("screen.settings.ai.no_answer")}` : name,
  };
}

/** The models of the server; the saved one stays in the list whatever happens. */
function Models({
  settings,
  readOnly,
  server,
}: TabProps & {
  server: LlmServerDto | undefined;
}) {
  const { t } = useTranslation();
  const { model } = settings.config.llm.local;
  const { value, choose, save } = useChoice(model, (it) => ({ field: "local_model", value: it }));
  const recommended = useQuery(recommendedQuery).data;
  // The server knows better: `phi` and `phi:latest` are the same model.
  const health = useQuery({ ...connectionQuery(settings), enabled: false }).data;
  const missing = health?.status === "model_missing";
  const text = (name: string) => {
    const known = recommended?.find(
      (it) => it.provider !== "anthropic" && it.model?.toLowerCase() === name.toLowerCase(),
    );
    return [
      name,
      name === model && missing && t("screen.settings.ai.not_installed"),
      known && t(`llm.recommended.${known.when}`),
    ]
      .filter(Boolean)
      .join(" · ");
  };
  const models = server?.models ?? [];
  const names = models.includes(model) ? models : [model, ...models];
  return (
    <div>
      <SelectOther
        label={t("screen.settings.ai.model")}
        value={value}
        options={names.map((name) => ({ value: name, text: text(name) }))}
        disabled={readOnly}
        onSelect={choose}
      >
        <Saved save={save} />
      </SelectOther>
      <SaveError error={save.error} />
    </div>
  );
}
