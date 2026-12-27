import { CircleAlert, X } from "lucide-react";
import { useTranslation } from "react-i18next";

import { errorText, isCmdError } from "../api/errors";
import { useAppStore } from "../store/app";
import { useToastStore } from "../store/toast";
import { Button } from "./Button";

/** The error of an action that has failed after the screen went on (SPEC-11 §5). */
export function Toast() {
  const { t } = useTranslation();
  const { failure, close } = useToastStore();
  if (!failure) {
    return null;
  }
  const { title, error } = failure;
  const record = isCmdError(error) ? error.journal_id : null;
  return (
    <div
      role="alert"
      className="fixed right-6 bottom-20 z-20 flex max-w-100 gap-2 rounded-panel border border-danger bg-danger-bg p-3 shadow-lg"
    >
      <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-danger" />
      <div className="min-w-0 flex-1">
        <p className="font-semibold text-danger">{title}</p>
        <p className="mt-1 wrap-anywhere select-text">{errorText(error)}</p>
        {record !== null && (
          <p className="mt-2">
            <Button
              variant="link"
              onClick={() => {
                close();
                useAppStore.getState().openJournal(record);
              }}
            >
              {t("toast.details")}
            </Button>
          </p>
        )}
      </div>
      <button
        type="button"
        aria-label={t("screen.common.close")}
        className="grid size-6 shrink-0 place-items-center rounded-control hover:bg-hover"
        onClick={close}
      >
        <X aria-hidden className="size-4" />
      </button>
    </div>
  );
}
