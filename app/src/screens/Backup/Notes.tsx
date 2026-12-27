import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { findingsQuery } from "../../api/backup";
import type { EstimateBlocker, EstimateWarning, Finding } from "../../bindings";
import { Choice } from "../../components/Choice";
import { ErrorText } from "../../components/ErrorText";
import { Rescan } from "../../components/Rescan";
import { Warning } from "../../components/Warning";
import { findingTitle } from "../../lib/finding-title";
import { formatBytes } from "../../lib/format";

/** The findings by id if `needed`; `undefined` until they are here. */
function useFindings(needed: boolean): Map<string, Finding> | undefined {
  const { data, error } = useQuery({ ...findingsQuery, enabled: needed });
  // Without them the messages are less exact, but they are there.
  return data ?? (error ? new Map() : undefined);
}

interface BlockersProps {
  blockers: EstimateBlocker[];
  free: number;
  /** The target is a whole drive. */
  drive: boolean;
  encrypt: boolean;
}

/** Why the backup cannot start, and what to do about it (SPEC-11 §4.14). */
export function Blockers({ blockers, free, drive, encrypt }: BlockersProps) {
  const { t, i18n } = useTranslation();
  const findings = useFindings(blockers.some(({ kind }) => kind === "target_inside_source"));
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const text = (blocker: EstimateBlocker): string => {
    switch (blocker.kind) {
      case "insufficient_space": {
        const args = { required: size(blocker.required_bytes), free: size(free) };
        const space = t("screen.backup.blocker.space", args);
        return encrypt ? `${space} ${t("screen.backup.blocker.space_encrypted")}` : space;
      }
      case "fs_limit": {
        const { subject, bytes, max_bytes } = blocker;
        const key = subject === "archive" && encrypt ? "archive_encrypted" : subject;
        const args = { size: size(bytes), max: size(max_bytes) };
        return t(`screen.backup.blocker.fs_limit.${key}`, args);
      }
      case "target_inside_source": {
        const title = findings?.get(blocker.finding)?.title;
        return title === undefined
          ? t("screen.backup.blocker.inside_unknown")
          : t("screen.backup.blocker.inside", { title: findingTitle(t, title) });
      }
      case "not_writable":
        return t(`screen.backup.blocker.not_writable.${drive ? "drive" : "folder"}`);
      case "encrypt_with_dir":
        return t("screen.backup.encryption.only_zip");
    }
  };
  return blockers.map((blocker, index) => <ErrorText key={index} error={text(blocker)} />);
}

type Huge = Extract<EstimateWarning, { kind: "huge_file" }>;

/** Files over 50 GiB the user wants: the size by the finding. Another size is another file. */
export type Confirmed = Partial<Record<string, number>>;

/** The files the user must still confirm. */
export function unconfirmed(warnings: EstimateWarning[], confirmed: Confirmed): Huge[] {
  return warnings.filter(
    (it): it is Huge => it.kind === "huge_file" && confirmed[it.finding] !== it.bytes,
  );
}

interface WarningsProps {
  warnings: EstimateWarning[];
  /** The program itself has administrator rights now, whatever the scan had. */
  elevated: boolean;
  confirmed: Confirmed;
  onConfirm: (confirmed: Confirmed) => void;
  /** The user wanted to start without confirming a huge file. */
  asked: boolean;
}

/** What concerns the whole backup, not its target (SPEC-11 §4.14). */
export function Warnings({ warnings, elevated, confirmed, onConfirm, asked }: WarningsProps) {
  const { t, i18n } = useTranslation();
  const needRights = elevated
    ? []
    : warnings.flatMap((it) => (it.kind === "requires_elevation" ? it.ids : []));
  const huge = warnings.filter((it) => it.kind === "huge_file");
  const findings = useFindings(needRights.length + huge.length > 0);
  const isDrivers = (id: string) => {
    const target = findings?.get(id)?.target;
    return target?.kind === "system_export" && target.exporter_id === "drivers";
  };
  const others = needRights.filter((id) => !isDrivers(id)).length;
  const unknown = warnings.flatMap((it) => (it.kind === "unknown_size" ? it.ids : [])).length;
  const has = (kind: EstimateWarning["kind"]) => warnings.some((it) => it.kind === kind);
  return (
    <div className="flex flex-col gap-3">
      {huge.map(({ finding, bytes }) => {
        const title = findings?.get(finding)?.title;
        const missing = asked && confirmed[finding] !== bytes;
        const id = `huge-${finding}`;
        return (
          <div key={finding}>
            <Choice
              type="checkbox"
              data-huge
              label={t("screen.backup.huge.confirm", { size: formatBytes(bytes, i18n.language) })}
              hint={title === undefined ? undefined : findingTitle(t, title)}
              aria-invalid={missing}
              aria-describedby={missing ? id : undefined}
              checked={confirmed[finding] === bytes}
              onChange={(event) => {
                onConfirm({ ...confirmed, [finding]: event.target.checked ? bytes : undefined });
              }}
            />
            {missing && (
              <div id={id}>
                <ErrorText error={t("screen.backup.huge.missing")} />
              </div>
            )}
          </div>
        );
      })}
      {findings && needRights.length > others && (
        <Warning>{t("screen.backup.warning.drivers")}</Warning>
      )}
      {findings && others > 0 && (
        <Warning>{t("screen.backup.warning.elevation", { count: others })}</Warning>
      )}
      {unknown > 0 && (
        <Warning>{t("screen.backup.warning.unknown_size", { count: unknown })}</Warning>
      )}
      {has("large_selection") && <Warning>{t("screen.backup.warning.large")}</Warning>}
      {has("exclusions_changed") && (
        <div className="flex flex-wrap items-center gap-3">
          <Warning>{t("screen.backup.warning.exclusions")}</Warning>
          <Rescan label={t("screen.backup.warning.rescan")} />
        </div>
      )}
    </div>
  );
}
