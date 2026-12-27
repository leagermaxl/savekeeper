import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { FolderSummary, TargetStats } from "../../bindings";
import { formatBytes, formatShortDay } from "../../lib/format";
import type { Item } from "../../lib/results/tree";
import type { View } from "../../store/results";
import { Ignore } from "./Ignore";

/** The numbers of a finding and, for an unknown folder, what is known about its files. */
export function Contents({ item, view }: { item: Item; view: View }) {
  const { t } = useTranslation();
  const { stats, target, category } = item.finding;
  const unknown = category === "unknown" && target.kind === "file_set";
  const summary = unknown
    ? view.report.unknown_summaries.find(({ path }) => path === target.root)
    : undefined;
  const exported = target.kind === "registry" || target.kind === "system_export";
  return (
    <>
      {stats ? (
        <Stats stats={stats} folder={target.kind === "file_set"} />
      ) : (
        <p>{t(`screen.results.details.${exported ? "size_later" : "not_measured"}`)}</p>
      )}
      {summary && <Summary summary={summary} />}
      {unknown && <Ignore item={item} />}
    </>
  );
}

type Line = [name: string, value: string | false];

function Stats({ stats, folder }: { stats: TargetStats; folder: boolean }) {
  const { t, i18n } = useTranslation();
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  const day = (date: string | null) =>
    date !== null && formatShortDay(new Date(date), i18n.language);
  const count = (value: number) => t("screen.results.details.count", { count: value });
  const { newest_mtime: newest, oldest_mtime: oldest, largest_file_bytes: largest } = stats;
  const lines: Line[] = [
    ["size", size(stats.total_bytes)],
    ["files", folder && count(stats.file_count)],
    ["folders", folder && stats.dir_count > 0 && count(stats.dir_count)],
    ["changed", day(newest)],
    ["oldest", oldest !== newest && day(oldest)],
    ["largest", stats.file_count > 1 && largest !== null && size(largest)],
    ["cloud_only", stats.cloud_only_files > 0 && size(stats.cloud_only_bytes)],
    ["locked", stats.locked_files > 0 && count(stats.locked_files)],
  ];
  return (
    <>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        {lines.map(
          ([name, value]) =>
            value !== false && (
              <div key={name} className="contents">
                <dt className="text-text-secondary">{t(`screen.results.details.${name}`)}</dt>
                <dd className="text-right tabular-nums">{value}</dd>
              </div>
            ),
        )}
      </dl>
      {stats.truncated && <p>{t("screen.results.details.truncated")}</p>}
    </>
  );
}

/** Extensions in the list: the rest of the 15 says little. */
const EXTENSIONS = 6;

/** SPEC-11 FR-11-06. How fresh it is and its size are above. */
function Summary({ summary }: { summary: FolderSummary }) {
  const { t, i18n } = useTranslation();
  const { ext_histogram, top_children, markers } = summary;
  const size = (bytes: number) => formatBytes(bytes, i18n.language);
  return (
    <>
      {markers.length > 0 && (
        <Part title={t("screen.results.details.markers")}>
          <ul className="flex list-disc flex-col gap-1 pl-4">
            {markers.map((marker) => (
              <li key={marker}>{t(`screen.results.details.marker.${marker}`)}</li>
            ))}
          </ul>
        </Part>
      )}
      {ext_histogram.length > 0 && (
        <Part title={t("screen.results.details.extensions")}>
          <Sizes
            lines={ext_histogram.slice(0, EXTENSIONS).map(({ ext, count, bytes }) => ({
              name: ext === "" ? t("screen.results.details.no_extension") : `.${ext}`,
              count: t("screen.results.details.count", { count }),
              size: size(bytes),
            }))}
          />
        </Part>
      )}
      {top_children.length > 0 && (
        <Part title={t("screen.results.details.subfolders")}>
          <Sizes lines={top_children.map(({ name, bytes }) => ({ name, size: size(bytes) }))} />
        </Part>
      )}
    </>
  );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div>
      <h4 className="mb-1 text-text-secondary">{title}</h4>
      {children}
    </div>
  );
}

function Sizes({ lines }: { lines: { name: string; count?: string; size: string }[] }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {lines.map(({ name, count, size }) => (
        <li key={name} className="flex gap-3 tabular-nums">
          <span title={name} className="min-w-0 flex-1 truncate">
            {name}
          </span>
          {count !== undefined && <span className="text-text-secondary">{count}</span>}
          <span className="w-18 shrink-0 text-right">{size}</span>
        </li>
      ))}
    </ul>
  );
}
