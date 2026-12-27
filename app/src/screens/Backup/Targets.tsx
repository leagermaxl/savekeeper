import { useMutation } from "@tanstack/react-query";
import { useEffect, useId, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { refreshBackup } from "../../api/backup";
import { drivesQuery, queryClient } from "../../api/queries";
import type { BackupEstimate } from "../../bindings";
import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { ErrorText } from "../../components/ErrorText";
import { PathText } from "../../components/PathText";
import { Warning } from "../../components/Warning";
import { formatBytes } from "../../lib/format";
import { pickFolder } from "../../lib/pick-folder";
import { Blockers } from "./Notes";
import { freeBytes, fsName, isGone, targetOf, type OnSystem, type Place, type Target } from "./places";
import { StalePartial } from "./StalePartial";

/** What the list says on its own. */
export type Said = { kind: "gone"; letter: string } | { kind: "deleted" };

/** What is known about the chosen place. */
export interface Checked {
  estimate: BackupEstimate | undefined;
  error: unknown;
}

interface Props {
  /** `undefined` while the drives are being read. */
  places: Place[] | undefined;
  /** The folder the user has picked; it stays in the list. */
  folder: string | undefined;
  target: Target | undefined;
  checked: Checked;
  /** Free space the backup needs. */
  required: number | undefined;
  encrypt: boolean;
  said: Said | undefined;
  /** The user wanted to start without a target. */
  missing: boolean;
  list: RefObject<HTMLDivElement>;
  onChoose: (target: Target) => void;
  /** `focusLost`: the focus was in the row that goes away. */
  onDeleted: (focusLost: boolean) => void;
  /** A row went away with the focus for another reason. */
  onFocusLost: () => void;
}

/** What a row says after the name of the place, as far as it is known before the check. */
interface RowInfo {
  type?: string | null;
  fs?: string | null;
  free?: number;
  onSystem?: OnSystem;
}

/** «Where to save»: drives, the best ones first, and any folder (SPEC-11 §4.14). */
export function Targets(props: Props) {
  const { places, folder, target, checked, required, encrypt, said, missing, list } = props;
  const { onChoose, onDeleted, onFocusLost } = props;
  const { t, i18n } = useTranslation();
  const ids = { title: useId(), radios: useId(), missing: useId() };
  const pick = useMutation({
    mutationFn: () => {
      const chosen = places?.find(({ key }) => target?.kind === "drive" && target.key === key);
      return pickFolder(t("screen.backup.where"), chosen?.dir);
    },
    onSuccess: (path) => {
      if (path !== null) {
        onChoose(targetOf(path, places ?? []));
      }
    },
  });

  // The chosen drive was unplugged, and the focus was on it.
  useEffect(() => {
    if (said?.kind === "gone" && document.activeElement === document.body) {
      list.current?.focus();
    }
  }, [said, list]);

  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const enough = (free: number) => required === undefined || free >= required;
  const isGood = (place: Place) => !place.onSystem && enough(freeBytes(place) ?? Infinity);

  const row = (
    it: Target,
    id: string,
    name: ReactNode,
    { type, fs, free, onSystem }: RowInfo = {},
  ) => {
    const chosen =
      target?.kind === "drive"
        ? it.kind === "drive" && it.key === target.key
        : it.kind === target?.kind;
    const failed = chosen && checked.error !== null;
    // After a failure the last answer is out of date, and the backend has forgotten the leftovers.
    const found = chosen && !failed ? checked.estimate : undefined;
    const gone = found !== undefined && isGone(found);
    const known = gone ? undefined : (found?.free_bytes ?? free);
    // Only the check tells it of a folder and of a network drive.
    const share = it.kind === "folder" && found?.fs_kind.kind === "network";
    const system = share ? t("screen.backup.network_folder") : (fs ?? (found && fsName(found.fs_kind)));
    const about = `${ids.radios}-${id}`;
    const has = (kind: "target_on_system_drive" | "target_on_system_disk") =>
      found?.warnings.some((warning) => warning.kind === kind) ?? false;
    const leftovers = found?.warnings.filter((warning) => warning.kind === "stale_partial") ?? [];
    const texts = leftovers.map((_, index) => `${about}-stale-${String(index)}`);
    return (
      <div key={id}>
        <Choice
          type="radio"
          name={ids.radios}
          label={
            <span className="flex flex-wrap gap-x-4">
              {name} <span className="w-32">{[type, system].filter(Boolean).join(" · ")}</span>{" "}
              <span className="w-32">
                {known !== undefined
                  ? t("screen.backup.space.free", { size: size(known) })
                  : t(gone || failed ? "screen.backup.space.gone" : "screen.backup.space.unknown")}
              </span>{" "}
              {known !== undefined && required !== undefined && (
                <span className={enough(known) ? "" : "text-danger"}>
                  {enough(known)
                    ? t("screen.backup.space.enough")
                    : t("screen.backup.space.need", { size: size(required) })}
                </span>
              )}
            </span>
          }
          checked={chosen}
          aria-describedby={[about, ...texts].join(" ")}
          onChange={() => {
            onChoose(it);
          }}
        />
        <div id={about} className="ml-6 flex flex-col gap-1">
          {(onSystem === "drive" || has("target_on_system_drive")) && (
            <Warning>{t("screen.backup.warning.system_drive")}</Warning>
          )}
          {(onSystem === "disk" || has("target_on_system_disk")) && (
            <Warning>{t("screen.backup.warning.system_disk")}</Warning>
          )}
          {failed && <ErrorText error={checked.error} />}
          {found && (
            <Blockers
              blockers={found.blockers}
              free={found.free_bytes}
              drive={it.kind === "drive"}
              encrypt={encrypt}
            />
          )}
        </div>
        {leftovers.length > 0 && (
          <ul className="my-2 ml-6 flex flex-col gap-3">
            {leftovers.map((leftover, index) => (
              <StalePartial
                key={leftover.path}
                leftover={leftover}
                textId={texts[index] as string}
                onDeleted={onDeleted}
                onFocusLost={onFocusLost}
              />
            ))}
          </ul>
        )}
      </div>
    );
  };

  return (
    <section aria-labelledby={ids.title}>
      <div className="flex items-center justify-between gap-4">
        <h2 id={ids.title} className="text-panel font-semibold">
          {t("screen.backup.where")}
        </h2>
        <Button
          onClick={() => {
            void queryClient.invalidateQueries({ queryKey: drivesQuery.queryKey });
            void refreshBackup();
          }}
        >
          {t("screen.backup.refresh")}
        </Button>
      </div>
      {places && !places.some(isGood) && <p className="mt-2">{t("screen.backup.no_drives")}</p>}
      <div
        ref={list}
        role="radiogroup"
        tabIndex={-1}
        aria-labelledby={ids.title}
        aria-describedby={missing ? ids.missing : undefined}
        className="mt-2 flex flex-col gap-2 outline-none"
      >
        {places?.map((place) => {
          const { key, drive, onSystem } = place;
          const { letter, label, kind, bus, fs } = drive;
          const type =
            bus === "usb"
              ? "USB"
              : kind === "removable"
                ? t("screen.welcome.where.removable")
                : kind === "network"
                  ? t("screen.backup.network")
                  : null;
          return row(
            { kind: "drive", key, letter },
            key,
            <span className="w-40 truncate">{label ? `${letter}: ${label}` : `${letter}:`}</span>,
            { type, fs, free: freeBytes(place), onSystem },
          );
        })}
        {folder !== undefined &&
          row(
            { kind: "folder", path: folder },
            "folder",
            <span className="max-w-56 min-w-40">
              <PathText path={folder} />
            </span>,
          )}
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-3">
        <Button
          onClick={() => {
            if (!pick.isPending) {
              pick.mutate();
            }
          }}
        >
          {t("screen.backup.other_folder")}
        </Button>
        {/* Always there: screen readers follow the changes inside it. */}
        <span role="status">
          {target && !checked.estimate && checked.error === null
            ? t("screen.backup.checking")
            : said?.kind === "gone"
              ? t("screen.backup.gone", { drive: `${said.letter}:` })
              : said?.kind === "deleted" && t("screen.backup.stale.deleted")}
        </span>
      </div>
      {missing && (
        <div id={ids.missing} className="mt-2">
          <ErrorText error={t("screen.backup.choose")} />
        </div>
      )}
      {pick.error && (
        <div className="mt-2">
          <ErrorText error={pick.error} />
        </div>
      )}
    </section>
  );
}
