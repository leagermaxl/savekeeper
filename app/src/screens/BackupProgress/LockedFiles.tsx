import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { commands, type LockedAppDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { PathText } from "../../components/PathText";
import { useBackupStore, type Locked } from "../../store/backup";

/** Files of an unknown program that are shown; the report has all of them. */
const MAX_FILES = 100;

/** Several programs may hold the same file. */
function countFiles(apps: LockedAppDto[]): number {
  return new Set(apps.flatMap(({ files }) => files)).size;
}

/** What came of the last «Try again» and what is still locked; empty while nothing is. */
export function useLockedText(locked: Locked | undefined): string {
  const { t } = useTranslation();
  if (!locked) {
    return "";
  }
  if (locked.answered) {
    return t("screen.backup.locked.answered");
  }
  const { apps, retried } = locked;
  return [
    retried && t("screen.backup.locked.saved", { count: retried.saved }),
    retried && retried.failed > 0 && t("screen.backup.locked.failed", { count: retried.failed }),
    t("screen.backup.locked.title", { count: countFiles(apps) }),
  ]
    .filter(Boolean)
    .join(" ");
}

/** The files other programs hold: the backup waits for the user (SPEC-11 §4.14). */
export function LockedFiles({ job, locked }: { job: string; locked: Locked }) {
  const { t } = useTranslation();
  const heading = useRef<HTMLHeadingElement>(null);
  const [error, setError] = useState<unknown>();
  const { apps, retried, answered } = locked;

  // Not a button: Enter that was meant for something else must not answer.
  useEffect(() => {
    heading.current?.focus();
  }, []);

  const answer = (send: (job: string) => Promise<null>) => {
    if (answered) {
      return;
    }
    setError(undefined);
    const { setAnswered } = useBackupStore.getState();
    // Before the answer: the next question may come sooner than it.
    setAnswered(true);
    send(job).catch((refusal: unknown) => {
      setAnswered(false);
      setError(refusal);
    });
  };

  return (
    <section
      aria-labelledby="locked-files"
      className="mt-6 rounded-panel border border-warning bg-warning-bg p-4"
    >
      <h2
        id="locked-files"
        ref={heading}
        tabIndex={-1}
        className="font-semibold outline-none select-text"
      >
        {t("screen.backup.locked.title", { count: countFiles(apps) })}
      </h2>
      {retried && (
        <p className="mt-1">
          {t("screen.backup.locked.saved", { count: retried.saved })}
          {retried.failed > 0 &&
            ` ${t("screen.backup.locked.failed", { count: retried.failed })}`}
        </p>
      )}
      <ul className="mt-3 flex flex-col gap-2">
        {apps.map(({ name, files }) => (
          <li key={name ?? ""}>
            {name === null ? (
              <Unknown files={files} />
            ) : (
              <span className="flex flex-wrap gap-x-4">
                <span className="min-w-56">{t("screen.backup.locked.close", { app: name })}</span>
                <span className="tabular-nums">
                  {t("screen.backup.locked.files", { count: files.length })}
                </span>
              </span>
            )}
          </li>
        ))}
      </ul>
      <div className="mt-4 flex flex-wrap items-center justify-end gap-2">
        {answered && <p className="mr-auto">{t("screen.backup.locked.answered")}</p>}
        <Button
          aria-disabled={answered}
          onClick={() => {
            answer(commands.finalizeBackup);
          }}
        >
          {t("screen.backup.locked.finish")}
        </Button>
        <Button
          variant="primary"
          aria-disabled={answered}
          onClick={() => {
            answer(commands.retryLocked);
          }}
        >
          {t("screen.backup.locked.retry")}
        </Button>
      </div>
      {error !== undefined && (
        <div className="mt-3">
          <ErrorText error={error} />
        </div>
      )}
    </section>
  );
}

/** Without a program to close only the paths help. */
function Unknown({ files }: { files: string[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const label = t("screen.backup.locked.unknown");
  return (
    <>
      <span className="flex flex-wrap gap-x-4">
        <span className="min-w-56">{label}</span>
        <span className="tabular-nums">
          {t("screen.backup.locked.files", { count: files.length })}
        </span>
        <Button
          variant="link"
          aria-expanded={open}
          aria-controls={open ? "unknown-files" : undefined}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {t(open ? "screen.backup.locked.hide" : "screen.backup.locked.show")}
        </Button>
      </span>
      {open && (
        <ul id="unknown-files" className="mt-2 flex flex-col gap-1 pl-4">
          {files.slice(0, MAX_FILES).map((file) => (
            <li key={file}>
              <PathText path={file} />
            </li>
          ))}
          {files.length > MAX_FILES && (
            <li>{t("screen.journal.more", { count: files.length - MAX_FILES })}</li>
          )}
        </ul>
      )}
    </>
  );
}
