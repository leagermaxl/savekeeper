import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { hasOwnSelection, rescan, START_SCAN } from "../api/mutations";
import { Button } from "./Button";
import { ConfirmInline } from "./ConfirmInline";
import { ErrorText } from "./ErrorText";

interface Props {
  label: string;
  /** For screen readers, if there are several such buttons. */
  accessibleName?: string;
  /** The only button of the screen that is the main one. */
  primary?: boolean;
  /** Without the question: after a scan that has failed there is nothing to ask. */
  confirmed?: boolean;
}

/**
 * Scans again with the options of the last scan. If the user has changed the selection, asks
 * first (SPEC-11 §4.17). In a flex row the question and an error take a line of their own.
 */
export function Rescan({ label, accessibleName, primary = false, confirmed = false }: Props) {
  const { t } = useTranslation();
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const check = useMutation({ mutationFn: hasOwnSelection });
  const start = useMutation({ mutationKey: START_SCAN, mutationFn: rescan });

  if (asking) {
    return (
      <div className="basis-full">
        <ConfirmInline
          question={t("screen.journal.rescan_question")}
          cancel={t("screen.common.cancel")}
          confirm={t("screen.journal.rescan_confirm")}
          onCancel={() => {
            setAsking(false);
          }}
          onConfirm={() => {
            setAsking(false);
            start.mutate();
          }}
        />
      </div>
    );
  }
  const error = check.error ?? start.error;
  return (
    <>
      <Button
        variant={primary ? "primary" : "default"}
        aria-label={accessibleName}
        // The focus comes back from the question.
        autoFocus={asking === false}
        onClick={() => {
          if (check.isPending || start.isPending) {
            return;
          }
          if (confirmed) {
            start.mutate();
            return;
          }
          check.mutate(undefined, {
            onSuccess: (changed) => {
              if (changed) {
                setAsking(true);
              } else {
                start.mutate();
              }
            },
          });
        }}
      >
        {label}
      </Button>
      {error && (
        <div className="basis-full">
          <ErrorText error={error} />
        </div>
      )}
    </>
  );
}
