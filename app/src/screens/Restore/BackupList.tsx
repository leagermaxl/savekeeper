import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { FoundBackupDto } from "../../bindings";
import { Choice } from "../../components/Choice";
import { PathText } from "../../components/PathText";
import { formatBytes, formatDate, formatDay } from "../../lib/format";

interface Props {
  backups: FoundBackupDto[];
  /** A file or a folder of the user that is not among them. */
  picked: string | undefined;
  chosen: string | undefined;
  disabled: boolean;
  onChoose: (path: string) => void;
  /** Below the chosen one. */
  children: ReactNode;
}

/** The backups on the drives, newest first, and the one the user has picked. */
export function BackupList({ backups, picked, chosen, disabled, onChoose, children }: Props) {
  const { t, i18n } = useTranslation();
  const name = useId();
  const row = (path: string, about?: ReactNode, size: number | null = null) => (
    <div key={path}>
      <Choice
        type="radio"
        name={name}
        label={
          <span className="block max-w-150 py-1">
            {about}
            <span className="flex gap-2 text-caption">
              <PathText path={path} />
              {size !== null && (
                <span className="shrink-0 text-text-secondary">
                  {" "}
                  {formatBytes(size, i18n.language)}
                </span>
              )}
            </span>
          </span>
        }
        checked={path === chosen}
        disabled={disabled}
        onChange={() => {
          onChoose(path);
        }}
      />
      {path === chosen && <div className="ml-6 empty:hidden">{children}</div>}
    </div>
  );
  return (
    <div
      role="radiogroup"
      aria-label={t("screen.restore.choose.list")}
      className="mt-3 flex flex-col gap-2"
    >
      {backups.map((backup) => row(backup.path, <About backup={backup} />, backup.size))}
      {picked !== undefined && row(picked)}
    </div>
  );
}

function About({ backup }: { backup: FoundBackupDto }) {
  const { t, i18n } = useTranslation();
  const { finished_at, encrypted, machine, status } = backup;
  const date = finished_at === null ? undefined : new Date(finished_at);
  const parts = [
    // Of an encrypted one only the beginning of the backup is known: from the name of the file.
    date
      ? (encrypted ? formatDay : formatDate)(date, i18n.language)
      : t("screen.restore.choose.unknown_date"),
    machine,
    encrypted && t("screen.restore.choose.encrypted"),
    status !== null && status !== "complete" && t(`screen.restore.choose.status.${status}`),
  ];
  return <span className="block">{parts.filter(Boolean).join(" · ")} </span>;
}
