import { useInfiniteQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { conflictsQuery } from "../../api/restore-conflicts";
import type { ConflictDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { formatDate } from "../../lib/format";
import type { RestoreItem } from "../../lib/restore/tree";
import { useRestoreStore } from "../../store/restore";

/** The files that are there already, different ones first, with both dates. */
export function Conflicts({ item: { key, finding } }: { item: RestoreItem }) {
  const { t } = useTranslation();
  const plan = useRestoreStore((state) => state.plan);
  const { data, error, hasNextPage, isFetchingNextPage, fetchNextPage } = useInfiniteQuery(
    conflictsQuery(key, plan),
  );
  return (
    <>
      <ul className="flex flex-col gap-2">
        {data?.pages.flat().map((it, index) => (
          <Conflict key={index} conflict={it} folder={finding.target} />
        ))}
      </ul>
      {error && <ErrorText error={error} />}
      {hasNextPage && (
        <Button
          onClick={() => {
            if (!isFetchingNextPage) {
              void fetchNextPage();
            }
          }}
        >
          {t("screen.restore.details.more")}
        </Button>
      )}
    </>
  );
}

function Conflict({ conflict, folder }: { conflict: ConflictDto; folder: string | null }) {
  const { t, i18n } = useTranslation();
  const { target, kind, action, saved_at, existing_at } = conflict;
  const date = (time: string | null) =>
    time === null
      ? t("screen.restore.details.unknown_date")
      : formatDate(new Date(time), i18n.language);
  const name = action.kind === "rename" ? { name: action.path.split("\\").pop() } : {};
  return (
    <li>
      <p title={target} className="font-mono text-caption wrap-anywhere select-text">
        {inside(target, folder)}
      </p>
      {kind === "identical" ? (
        <p className="text-text-secondary">{t("screen.restore.details.identical")}</p>
      ) : (
        <>
          <p className="text-text-secondary tabular-nums">
            {t("screen.restore.details.saved_at", { date: date(saved_at) })}
            <br />
            {t("screen.restore.details.existing_at", { date: date(existing_at) })}
          </p>
          <p>
            {kind === "type_mismatch"
              ? t("screen.restore.details.type_mismatch")
              : t(`screen.restore.details.action.${action.kind}`, name)}
          </p>
        </>
      )}
    </li>
  );
}

/** The path in the folder of the finding. */
function inside(path: string, folder: string | null): string {
  const start = folder === null ? "" : folder.replace(/\\?$/, "\\");
  return start !== "" && path.toLowerCase().startsWith(start.toLowerCase())
    ? path.slice(start.length)
    : path;
}
