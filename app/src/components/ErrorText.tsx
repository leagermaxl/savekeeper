import { CircleAlert } from "lucide-react";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { errorText, isCmdError } from "../api/errors";
import { takeLateFocus } from "../lib/return-focus";
import { useAppStore } from "../store/app";
import { Button } from "./Button";

interface Props {
  error: unknown;
  /** Said instead of the text of the error. */
  text?: string | undefined;
  /** In a dialog: the Journal would open behind it. */
  inDialog?: boolean;
}

/** Why an action has failed; screen readers say it at once. */
export function ErrorText({ error, text, inDialog = false }: Props) {
  const { t } = useTranslation();
  // The Journal shows the record itself.
  const inJournal = useAppStore((state) => state.screen === "journal");
  const record = isCmdError(error) && !inDialog && !inJournal ? error.journal_id : null;
  useEffect(() => {
    if (record !== null) {
      takeLateFocus();
    }
  }, [record]);
  return (
    <p role="alert" className="flex gap-2 text-danger select-text">
      <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
      <span>
        {text ?? errorText(error)}
        {record !== null && (
          <>
            {" "}
            <Button
              variant="link"
              data-return-focus={`error ${record}`}
              onClick={() => {
                useAppStore.getState().openJournal(record);
              }}
            >
              {t("toast.details")}
            </Button>
          </>
        )}
      </span>
    </p>
  );
}
