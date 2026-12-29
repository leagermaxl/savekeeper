import { useMutation, useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { chosenOptions, START_SCAN, startScan } from "../../api/mutations";
import { configQuery, drivesQuery, startInfoQuery } from "../../api/queries";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { RESTORE_ENTRY } from "../../lib/restore/entry";
import { useScanChoice } from "../../store/scan-choice";
import { Options } from "./Options";
import { driveOptions, llmMode, searchesAnything, type Chosen } from "./scan-options";
import { Summary } from "./Summary";
import { FoundBackup, RestoreButton } from "./ToRestore";

/** Starts a scan of what is chosen now. */
async function startChosen(): Promise<void> {
  await startScan(await chosenOptions(useScanChoice.getState()));
}

/** «Start scan» and what will be searched: in one line, or as settings after «Change». */
export function Start() {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const choice = useScanChoice();
  const info = useQuery(startInfoQuery).data;
  const { data: drives, error: noDrives } = useQuery(drivesQuery);
  const { data: config, error: noConfig } = useQuery(configQuery);
  const start = useMutation({ mutationKey: START_SCAN, mutationFn: startChosen });
  // Without them there is nothing to show or to change.
  const error = start.error ?? noDrives ?? noConfig;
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
        {RESTORE_ENTRY && <RestoreButton />}
        {!ready && <p id={ids.nothing}>{t("screen.welcome.nothing")}</p>}
      </div>
      {RESTORE_ENTRY && <FoundBackup />}
      {error && (
        <div className="mt-3">
          <ErrorText error={error} />
        </div>
      )}
      <div className="mt-3">
        <div id={ids.options} className={open ? "mb-3" : "inline"}>
          {chosen && (open ? <Options {...chosen} /> : <Summary {...chosen} />)}
        </div>{" "}
        {/* The same button in both states: after «Collapse» it still has the focus. */}
        {(chosen ?? !error) && (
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
        )}
      </div>
    </>
  );
}
