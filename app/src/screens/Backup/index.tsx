import { useQuery } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { estimateQuery, runningAppsQuery, setupQuery, sizeQuery } from "../../api/backup";
import { drivesQuery } from "../../api/queries";
import type { BackupFormat, BackupOptionsDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { formatBytes } from "../../lib/format";
import { useAppStore } from "../../store/app";
import { Encryption, type PasswordCheck } from "./Encryption";
import { NameFormat } from "./NameFormat";
import { unconfirmed, Warnings, type Confirmed } from "./Notes";
import { places, type Target } from "./places";
import { Targets, type Said } from "./Targets";

/** Why the last press of «Start backup» did not start one, if that is not said at a field. */
type Notice = "target" | "wait" | "huge" | "unavailable";

/**
 * The settings of a backup (SPEC-11 §4.14). What the user has not changed is `undefined` and
 * comes from the config and the selection.
 */
export function BackupSetup() {
  const { t, i18n } = useTranslation();
  const setup = useQuery(setupQuery);
  const drives = useQuery(drivesQuery);
  const apps = useQuery(runningAppsQuery).data ?? [];

  const [target, setTarget] = useState<Target>();
  const [folder, setFolder] = useState<string>();
  const [said, setSaid] = useState<Said>();
  const [ownFormat, setFormat] = useState<BackupFormat>();
  const [ownEncrypt, setEncrypt] = useState<boolean>();
  const [ownName, setName] = useState("");
  const [confirmed, setConfirmed] = useState<Confirmed>({});
  const [notice, setNotice] = useState<Notice>();
  const list = useRef<HTMLDivElement>(null);
  const whole = useRef<HTMLDivElement>(null);
  const password = useRef<PasswordCheck>(null);
  const noticeId = useId();

  const ready = setup.data !== undefined;
  const saved = setup.data?.config.backup;
  const sensitive = setup.data?.totals.sensitive_selected ?? 0;
  const format = ownFormat ?? saved?.format ?? "zip";
  // Only a ZIP can be encrypted. Back at ZIP the switch is as it was.
  const encrypt = format === "zip" && (ownEncrypt ?? (saved?.encrypt === true || sensitive > 0));
  const name = ownName === "" ? (setup.data?.name ?? "") : ownName;
  const options: BackupOptionsDto = { format, encrypt, huge_file_confirmed: false };

  const all = ready && drives.data ? places(drives.data, setup.data.info.system_drive) : undefined;
  const drive = all?.find(({ key }) => target?.kind === "drive" && target.key === key);
  if (all && target?.kind === "drive" && !drive) {
    // It was unplugged. If it comes back, the user chooses it again.
    setTarget(undefined);
    setSaid({ kind: "gone", letter: target.letter });
  }
  const dir = target?.kind === "folder" ? target.path : drive?.dir;

  const size = useQuery({ ...sizeQuery(options), enabled: ready });
  const { data: estimate, error } = useQuery({
    ...estimateQuery(dir ?? "", name, options),
    enabled: ready && dir !== undefined,
  });
  const blocked = dir !== undefined && (error !== null || Boolean(estimate?.blockers.length));
  const warnings = (error === null && estimate?.warnings) || [];
  const missing = unconfirmed(warnings, confirmed);

  const focusList = () => {
    const radios = list.current;
    // One query for both would find the first radio, not the chosen one.
    const radio =
      radios?.querySelector<HTMLElement>("input:checked") ?? radios?.querySelector("input");
    (radio ?? radios)?.focus();
  };

  const start = () => {
    if (!ready || blocked) {
      return;
    }
    setNotice(undefined);
    if (dir === undefined) {
      setNotice("target");
      focusList();
    } else if (encrypt && password.current?.check() == null) {
      // The field says what is wrong and has the focus.
    } else if (!estimate) {
      setNotice("wait");
    } else if (missing.length > 0) {
      setNotice("huge");
      const boxes = [...(whole.current?.querySelectorAll<HTMLInputElement>("[data-huge]") ?? [])];
      boxes.find((box) => !box.checked)?.focus();
    } else {
      // T-11-11 calls `start_backup` here with the password from `check`.
      setNotice("unavailable");
    }
  };

  // A notice goes away with its reason.
  const waiting = notice === "wait" && dir !== undefined && !estimate && error === null;
  const shown = waiting ? "wait" : notice === "unavailable" && !blocked ? "unavailable" : undefined;
  const bytes = (value: number) => formatBytes(value, i18n.language);
  const failed = setup.error ?? size.error ?? drives.error;
  return (
    <ScreenLayout
      wide
      title={t("screen.backup.title")}
      footer={
        <div className="flex flex-col gap-2">
          <p id={noticeId} role="status" className="empty:hidden">
            {blocked ? t("screen.backup.blocked") : shown && t(`screen.backup.notice.${shown}`)}
          </p>
          <div className="flex items-center gap-2">
            <p className="mr-auto tabular-nums">
              {size.data &&
                t(`screen.backup.size.${format}`, {
                  total: bytes(size.data.total_bytes),
                  archive: bytes(size.data.estimated_archive_bytes),
                })}
            </p>
            <Button
              onClick={() => {
                useAppStore.getState().go("results");
              }}
            >
              {t("screen.common.back")}
            </Button>
            <Button
              variant="primary"
              aria-disabled={!ready || blocked}
              aria-describedby={noticeId}
              onClick={start}
            >
              {t("screen.backup.start")}
            </Button>
          </div>
        </div>
      }
    >
      <div className="mt-4 flex flex-col gap-6">
        {failed && <ErrorText error={failed} />}
        {ready && (
          <>
            <Targets
              places={all}
              folder={folder}
              target={target}
              checked={{ estimate, error }}
              required={size.data?.required_bytes}
              encrypt={encrypt}
              said={said}
              missing={notice === "target" && dir === undefined}
              list={list}
              onChoose={(chosen) => {
                setTarget(chosen);
                setSaid(undefined);
                if (chosen.kind === "folder") {
                  setFolder(chosen.path);
                }
              }}
              onFocusLost={focusList}
              onDeleted={(focusLost) => {
                setSaid({ kind: "deleted" });
                if (focusLost) {
                  focusList();
                }
              }}
            />
            {apps.length > 0 && (
              <p>
                {t("screen.backup.close_first", {
                  apps: apps.map((app) => app.name).join(", "),
                })}
              </p>
            )}
            <Encryption
              zip={format === "zip"}
              on={encrypt}
              sensitive={sensitive}
              password={password}
              onChange={setEncrypt}
              onRestore={() => {
                setFormat("zip");
                setEncrypt(true);
              }}
            />
            <NameFormat name={name} format={format} onName={setName} onFormat={setFormat} />
            <div ref={whole} className="empty:hidden">
              <Warnings
                warnings={warnings}
                elevated={setup.data.info.is_elevated}
                confirmed={confirmed}
                onConfirm={setConfirmed}
                asked={notice === "huge"}
              />
            </div>
          </>
        )}
      </div>
    </ScreenLayout>
  );
}
