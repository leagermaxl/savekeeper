import { useMutation } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { isCmdError } from "../../api/errors";
import { addFolder } from "../../api/user-finding";
import { commands, type UserFindingOutcome } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { textOf } from "../../lib/results/rows";
import { useAddFolderStore } from "../../store/add-folder";
import { useAppStore } from "../../store/app";
import { useResultsStore } from "../../store/results";

/** «Add folder…» (SPEC-11 §4.13). Nothing is added during a scan or a backup. */
export function AddFolderButton() {
  const { t } = useTranslation();
  const reason = useId();
  const busy = useAddFolderStore((state) => state.step !== undefined);
  const otherJob = useAppStore(({ activeJob }) => activeJob !== undefined) && !busy;
  return (
    <>
      <Button
        // Gets the focus if there is no list.
        data-results-fallback
        aria-disabled={busy || otherJob || undefined}
        aria-describedby={otherJob ? reason : undefined}
        title={otherJob ? t("screen.results.add_folder.other_job") : undefined}
        onClick={() => {
          if (!busy && !otherJob) {
            void addFolder();
          }
        }}
      >
        {t("screen.results.add_folder.button")}
      </Button>
      {otherJob && (
        <span id={reason} className="sr-only">
          {t("screen.results.add_folder.other_job")}
        </span>
      )}
    </>
  );
}

/** What is happening to the folder, above the list; nothing if there is nothing to say. */
export function AddFolderState() {
  const { t } = useTranslation();
  const { step, job, outcome, error, forget } = useAddFolderStore();
  const cancel = useMutation({ mutationFn: (id: string) => commands.cancelJob(id) });
  const said = useOutcomeText(outcome);
  let content: ReactNode = null;
  if (step === "measuring") {
    content = (
      <>
        <span>{t("screen.results.add_folder.measuring")}</span>
        {job !== undefined && (
          <Button
            aria-disabled={cancel.isPending || undefined}
            onClick={() => {
              cancel.mutate(job);
            }}
          >
            {t("screen.common.cancel")}
          </Button>
        )}
      </>
    );
  } else if (error !== undefined || said !== undefined) {
    content = (
      <>
        {/* An alert is told by itself. */}
        {error !== undefined ? <Refusal error={error} /> : <span>{said}</span>}
        <button
          type="button"
          aria-label={t("screen.common.close")}
          className="grid size-7 shrink-0 place-items-center rounded-control hover:bg-hover"
          onClick={() => {
            forget();
            useResultsStore.setState({ grabFocus: true });
          }}
        >
          <X aria-hidden className="size-4" />
        </button>
      </>
    );
  }
  return (
    // Always there: otherwise a screen reader may miss the first text.
    <div role="status">
      {content !== null && (
        <div className="flex min-h-12 items-center justify-between gap-4 border-t border-border px-6 py-2">
          {content}
        </div>
      )}
    </div>
  );
}

function Refusal({ error }: { error: unknown }) {
  const { t } = useTranslation();
  // The settings allow the drive with Windows, here it is refused.
  const notAllowed = isCmdError(error) && error.code === "folder_not_allowed";
  return (
    <ErrorText
      error={error}
      text={notAllowed ? t("screen.results.add_folder.not_allowed") : undefined}
    />
  );
}

/** `undefined`: the new row with the focus says it all. */
function useOutcomeText(outcome: UserFindingOutcome | undefined): string | undefined {
  const { t } = useTranslation();
  const view = useResultsStore((state) => state.view);
  switch (outcome?.kind) {
    case "added":
      return outcome.also_selected > 0
        ? t("screen.results.add_folder.also_selected", { count: outcome.also_selected })
        : undefined;
    case "already_listed":
      return t("screen.results.add_folder.already_listed");
    case "already_included": {
      const item = view?.tree.byId.get(outcome.parent);
      const parent = view && item && textOf(item, view.texts);
      return parent && t("screen.results.add_folder.already_included", { parent });
    }
    case undefined:
      return undefined;
  }
}
