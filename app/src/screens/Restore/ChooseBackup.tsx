import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { isCmdError } from "../../api/errors";
import { drivesQuery } from "../../api/queries";
import { findAgain, foundBackupsQuery, openBackup } from "../../api/restore";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { pickBackupFile, pickFolder } from "../../lib/pick-folder";
import { useWindowReturn } from "../../lib/window-focus";
import { useAppStore } from "../../store/app";
import { useRestoreStore } from "../../store/restore";
import { BackupList } from "./BackupList";
import { OpenPassword } from "./OpenPassword";
import { OpeningState } from "./OpeningState";

/** Errors that the field of the password explains. */
const OF_PASSWORD = ["restore_bad_passphrase", "restore_passphrase_required"];

/** What a file is before anybody has read it. */
const looksEncrypted = (path: string) => /\.age$/i.test(path);

const samePath = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();

/** Step 1: which backup to restore. */
export function ChooseBackup() {
  const { t } = useTranslation();
  const found = useQuery(foundBackupsQuery);
  const drives = useQuery(drivesQuery);
  useWindowReturn(findAgain);
  const opening = useRestoreStore((state) => state.opening);
  const openError = useRestoreStore((state) => state.openError);
  // The backup that was opened last, or is being opened since before a reload of the page.
  const [before] = useState(() => useRestoreStore.getState().path);
  const [picked, setPicked] = useState(before);
  const [chosen, setChosen] = useState(before);
  /** The chosen backup is not in the list any more. */
  const [gone, setGone] = useState<string>();
  /** The backup `openError` is about. */
  const [asked, setAsked] = useState(before);
  /** Backups that have asked for a password although their names do not tell. */
  const [locked, setLocked] = useState<string[]>([]);
  // It lives only here (SPEC-11 §4.8).
  const [password, setPassword] = useState("");
  const [noPassword, setNoPassword] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const openButton = useRef<HTMLButtonElement>(null);

  const { data: backups } = found;
  const inList = (path: string) => backups?.find((it) => samePath(it.path, path));
  // What the user has picked is a row of its own, unless it is there anyway.
  if (picked !== undefined && inList(picked)) {
    setPicked(undefined);
  }
  const own = picked;
  const known = chosen === undefined ? undefined : inList(chosen);
  if (backups && !opening && chosen !== undefined && !known && chosen !== own) {
    // The drive was unplugged.
    setGone(chosen);
    setChosen(undefined);
    setPassword("");
  }
  const [first] = backups ?? [];
  if (chosen === undefined && first) {
    setChosen(first.path);
  }

  const choose = (path: string) => {
    setChosen(path);
    setGone(undefined);
    setPassword("");
    setNoPassword(false);
  };

  const code = isCmdError(openError) ? openError.code : undefined;
  if (code === "restore_passphrase_required" && asked !== undefined && !locked.includes(asked)) {
    setLocked([...locked, asked]);
  }
  const encrypted =
    chosen !== undefined &&
    (known?.encrypted === true || looksEncrypted(chosen) || locked.includes(chosen));
  const failed = openError !== undefined && asked === chosen && !opening ? openError : undefined;
  const ofPassword = encrypted && code !== undefined && OF_PASSWORD.includes(code);

  useEffect(() => {
    if (openError !== undefined && field.current) {
      field.current.focus();
      field.current.select();
    }
  }, [openError]);

  // «Cancel» goes away with the focus.
  const wasOpening = useRef(false);
  useEffect(() => {
    if (wasOpening.current && !opening && document.activeElement === document.body) {
      (field.current ?? openButton.current)?.focus();
    }
    wasOpening.current = opening !== undefined;
  }, [opening]);

  const open = () => {
    if (chosen === undefined || opening) {
      return;
    }
    if (encrypted && password === "") {
      setNoPassword(true);
      field.current?.focus();
      return;
    }
    setAsked(chosen);
    setGone(undefined);
    void openBackup(chosen, encrypted ? password : null);
  };

  const pick = useMutation({
    mutationFn: (kind: "file" | "folder") =>
      kind === "file"
        ? pickBackupFile(t("screen.restore.choose.title"), t("screen.restore.choose.files"))
        : pickFolder(t("screen.restore.choose.title")),
    onSuccess: (path) => {
      if (path !== null) {
        setPicked(path);
        choose(inList(path)?.path ?? path);
      }
    },
  });
  const pickButton = (kind: "file" | "folder") => (
    <Button
      aria-disabled={opening !== undefined || undefined}
      onClick={() => {
        if (!pick.isPending && !opening) {
          pick.mutate(kind);
        }
      }}
    >
      {t(`screen.restore.choose.other_${kind}`)}
    </Button>
  );

  const letter = gone?.match(/^([a-z]):/i)?.[1]?.toUpperCase();
  const unplugged =
    letter !== undefined && drives.data?.some((drive) => drive.letter === letter) === false;
  const nothing = backups?.length === 0 && own === undefined;
  return (
    <ScreenLayout
      wide
      title={t("screen.restore.choose.title")}
      onBack={() => {
        useAppStore.getState().go("welcome");
      }}
      footer={
        <div className="flex min-h-8 items-center gap-3">
          {opening && <OpeningState opening={opening} encrypted={encrypted} />}
          <span className="ml-auto" />
          <Button
            ref={openButton}
            variant="primary"
            aria-disabled={chosen === undefined || opening !== undefined}
            onClick={open}
          >
            {t("screen.restore.choose.open")}
          </Button>
        </div>
      }
    >
      <p role="status" className="empty:hidden">
        {found.isFetching
          ? t("screen.restore.choose.searching")
          : nothing && t("screen.restore.choose.none")}
      </p>
      <p role="status" className="empty:hidden">
        {gone !== undefined &&
          (unplugged
            ? t("screen.restore.choose.drive_gone", { drive: `${letter}:` })
            : t("screen.restore.choose.gone", { path: gone }))}
      </p>
      {found.error && <ErrorText error={found.error} />}
      <BackupList
        backups={backups ?? []}
        picked={own}
        chosen={known?.path ?? chosen}
        disabled={opening !== undefined}
        onChoose={choose}
      >
        {encrypted && (
          <OpenPassword
            ref={field}
            value={password}
            error={
              noPassword
                ? t("error.restore_passphrase_required")
                : failed !== undefined && ofPassword
                  ? failed
                  : undefined
            }
            disabled={opening !== undefined}
            onChange={(value) => {
              setPassword(value);
              setNoPassword(false);
            }}
            onEnter={open}
          />
        )}
        {failed !== undefined && !ofPassword && <ErrorText error={failed} />}
      </BackupList>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        {pickButton("file")}
        {pickButton("folder")}
        <Button onClick={findAgain}>{t("screen.restore.choose.refresh")}</Button>
      </div>
      {pick.error && (
        <div className="mt-2">
          <ErrorText error={pick.error} />
        </div>
      )}
    </ScreenLayout>
  );
}
