import { useMutation } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands, type ScanProgressDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ConfirmInline } from "../../components/ConfirmInline";
import { ErrorText } from "../../components/ErrorText";
import { useAppStore } from "../../store/app";

/** «Stop» with a question. The scan goes on until the answer (SPEC-11 FR-11-33). */
export function Stop({ progress }: { progress: ScanProgressDto | undefined }) {
  const { t } = useTranslation();
  const job = useAppStore((state) => state.activeJob?.id);
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const stop = useMutation({ mutationFn: (id: string) => commands.cancelJob(id) });

  if (progress?.state.kind === "stopping" || stop.isPending || stop.isSuccess) {
    return <Stopping />;
  }
  if (asking) {
    return (
      <ConfirmInline
        question={t("screen.scan.stop_question")}
        cancel={t("screen.scan.keep_going")}
        confirm={t("screen.scan.stop")}
        onCancel={() => {
          setAsking(false);
        }}
        onConfirm={() => {
          setAsking(false);
          if (job !== undefined) {
            stop.mutate(job);
          }
        }}
      />
    );
  }
  return (
    <>
      <Button
        // The focus comes back from the question.
        autoFocus={asking === false}
        onClick={() => {
          setAsking(true);
        }}
      >
        {t("screen.scan.stop")}
      </Button>
      {stop.error && (
        <div className="mt-3">
          <ErrorText error={stop.error} />
        </div>
      )}
    </>
  );
}

/** Instead of the buttons, with their focus. */
function Stopping() {
  const { t } = useTranslation();
  const text = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    text.current?.focus();
  }, []);
  return (
    <p ref={text} tabIndex={-1} className="outline-none">
      {t("screen.scan.stopping")}
    </p>
  );
}
