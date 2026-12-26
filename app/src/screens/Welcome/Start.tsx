import { useMutation, useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { START_SCAN, startScan } from "../../api/mutations";
import { configQuery, drivesQuery, queryClient, startInfoQuery } from "../../api/queries";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { useScanChoice } from "../../store/scan-choice";
import { Options } from "./Options";
import { driveOptions, llmMode, scanOptions, searchesAnything, type Chosen } from "./scan-options";
import { Summary } from "./Summary";

/** Starts a scan of what is chosen now, even if the drives are still being read. */
async function startChosen(): Promise<void> {
  const [drives, config] = await Promise.all([
    queryClient.query({ ...drivesQuery, staleTime: "static" }),
    queryClient.query({ ...configQuery, staleTime: "static" }),
  ]);
  // Not waited for: Rust adds the system drive and skips a cloud without a key by itself.
  const info = queryClient.getQueryData(startInfoQuery.queryKey);
  const choice = useScanChoice.getState();
  await startScan(
    scanOptions(
      choice.collectors,
      driveOptions(drives, info?.system_drive ?? null, config, choice.drives),
      llmMode(config, choice.llm, info?.cloud_key ?? true),
    ),
  );
}

/** «Start scan» and what will be searched: in one line, or as settings after «Change». */
export function Start() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const choice = useScanChoice();
  const info = useQuery(startInfoQuery).data;
  const drives = useQuery(drivesQuery).data;
  const config = useQuery(configQuery).data;
  const start = useMutation({ mutationKey: START_SCAN, mutationFn: startChosen });
  const ids = { options: useId(), nothing: useId() };

  const ready = searchesAnything(choice.collectors);
  const cloudKey = info?.cloud_key ?? true;
  const chosen: Chosen | undefined = drives &&
    config && {
      collectors: choice.collectors,
      drives: driveOptions(drives, info?.system_drive ?? null, config, choice.drives),
      llm: llmMode(config, choice.llm, cloudKey),
      cloudKey,
      extraRoots: info?.extra_roots ?? 0,
    };
  return (
    <>
      <div className="flex items-center gap-3">
        <Button
          variant="primary"
          aria-disabled={!ready}
          aria-describedby={ready ? undefined : ids.nothing}
          onClick={() => {
            if (ready && !start.isPending) {
              start.mutate();
            }
          }}
        >
          {t("screen.welcome.start")}
        </Button>
        {!ready && <p id={ids.nothing}>{t("screen.welcome.nothing")}</p>}
      </div>
      {start.error && (
        <div className="mt-3">
          <ErrorText error={start.error} />
        </div>
      )}
      <div className="mt-3">
        <div id={ids.options} className={open ? "mb-3" : "inline"}>
          {chosen && (open ? <Options {...chosen} /> : <Summary {...chosen} />)}
        </div>{" "}
        {/* The same button in both states: after «Collapse» it still has the focus. */}
        <Button
          variant="link"
          aria-expanded={open}
          aria-controls={ids.options}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {t(open ? "screen.welcome.collapse" : "screen.welcome.change")}
        </Button>
      </div>
    </>
  );
}
