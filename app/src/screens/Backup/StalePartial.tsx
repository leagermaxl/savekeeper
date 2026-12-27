import { useMutation } from "@tanstack/react-query";
import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { refreshEstimate } from "../../api/backup";
import { commands, type EstimateWarning } from "../../bindings";
import { Button } from "../../components/Button";
import { ConfirmInline } from "../../components/ConfirmInline";
import { ErrorText } from "../../components/ErrorText";
import { OpenPath } from "../../components/OpenPath";
import { PathText } from "../../components/PathText";
import { formatBytes, formatDate } from "../../lib/format";

export type Leftover = Extract<EstimateWarning, { kind: "stale_partial" }>;

interface Props {
  leftover: Leftover;
  /** Of the text about it, for the radio button of its place. */
  textId: string;
  /** Its row goes away, and the focus with it if `focusLost`. */
  onDeleted: (focusLost: boolean) => void;
  /** The row goes away with the focus because the place was checked again. */
  onFocusLost: () => void;
}

/** An unfinished backup. Only the user deletes it, after a question (SPEC-11 FR-11-24). */
export function StalePartial({ leftover, textId, onDeleted, onFocusLost }: Props) {
  const { t, i18n } = useTranslation();
  const { path, modified, bytes } = leftover;
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const row = useRef<HTMLLIElement>(null);
  const lost = useRef(onFocusLost);
  useLayoutEffect(() => {
    lost.current = onFocusLost;
  });
  useLayoutEffect(() => {
    const element = row.current;
    // Runs while the row is still in the page.
    return () => {
      if (element?.contains(document.activeElement)) {
        lost.current();
      }
    };
  }, []);
  const remove = useMutation({
    mutationFn: () => commands.deleteStalePartial(path),
    onSuccess: () => {
      // The user may be typing somewhere else by now.
      const focus = document.activeElement;
      onDeleted(focus === document.body || row.current?.contains(focus) === true);
    },
    // After a failure too: a part of it may be gone.
    onSettled: () => {
      void refreshEstimate();
    },
  });
  const date = modified === null ? undefined : formatDate(new Date(modified), i18n.language);
  const size = bytes === null ? undefined : formatBytes(bytes, i18n.language);
  const known = date === undefined ? "unknown" : size === undefined ? "date" : "date_size";
  const name = path.slice(path.lastIndexOf("\\") + 1);
  const about = (action: string) => t("screen.settings.action_for", { action, name });
  return (
    <li ref={row}>
      <div id={textId}>
        <p className="font-semibold">{t("screen.backup.stale.title")}</p>{" "}
        <PathText path={path} />{" "}
        <p className="text-text-secondary">{[date, size].filter(Boolean).join(" · ")}</p>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-2">
        {asking ? (
          <ConfirmInline
            question={t(`screen.backup.stale.question.${known}`, { date, size })}
            cancel={t("screen.backup.stale.keep")}
            confirm={t("screen.backup.stale.delete")}
            onCancel={() => {
              setAsking(false);
            }}
            onConfirm={() => {
              setAsking(false);
              remove.mutate();
            }}
          />
        ) : (
          <>
            <OpenPath
              target={{ kind: "stale_partial", path }}
              label={t("screen.common.open_folder")}
              accessibleName={about(t("screen.common.open_folder"))}
            />
            <Button
              aria-label={about(t("screen.backup.stale.delete"))}
              // The focus comes back from the question.
              autoFocus={asking === false}
              aria-disabled={remove.isPending}
              onClick={() => {
                if (!remove.isPending) {
                  remove.reset();
                  setAsking(true);
                }
              }}
            >
              {t("screen.backup.stale.delete")}
            </Button>
          </>
        )}
        <span role="status">{remove.isPending && t("screen.backup.stale.deleting")}</span>
      </div>
      {remove.error && (
        <div className="mt-2">
          <ErrorText error={remove.error} />
        </div>
      )}
    </li>
  );
}
