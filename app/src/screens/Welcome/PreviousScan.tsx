import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { isCmdError } from "../../api/errors";
import { openScan } from "../../api/mutations";
import { recentScansQuery } from "../../api/queries";
import type { ScanSummaryDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";
import { age, formatDate, formatTime } from "../../lib/format";

/** The last scan of this user on this computer (SPEC-11 FR-11-16). */
export function PreviousScan() {
  const { t } = useTranslation();
  const { data: scans, dataUpdatedAt, error } = useQuery(recentScansQuery);
  const open = useMutation({ mutationFn: openScan });
  const last = scans?.[0];
  const busy = isCmdError(open.error) && open.error.code === "busy";
  // The file stays, but offering it again makes no sense. What is known already is still offered
  // if only the next look at the list has failed.
  const failed = (busy ? null : open.error) ?? (last ? null : error);
  if (failed) {
    return (
      <div className="mt-8 border-t border-border pt-4">
        <ErrorText error={failed} />
      </div>
    );
  }
  if (!last) {
    return null;
  }
  return (
    <div className="mt-8 border-t border-border pt-4">
      <div className="flex items-center justify-between gap-6">
        <Description scan={last} now={new Date(dataUpdatedAt)} />
        <Button
          onClick={() => {
            if (!open.isPending) {
              open.mutate(last.scan_id);
            }
          }}
        >
          {t("screen.welcome.previous.open")}
        </Button>
      </div>
      {busy && (
        <div className="mt-3">
          <ErrorText error={open.error} />
        </div>
      )}
    </div>
  );
}

function Description({ scan, now }: { scan: ScanSummaryDto; now: Date }) {
  const { t, i18n } = useTranslation();
  const date = new Date(scan.finished_at);
  const day = age(date, now);
  if (day === "old") {
    return (
      <Warning>
        {t("screen.welcome.previous.old", { date: formatDate(date, i18n.language) })}
      </Warning>
    );
  }
  return (
    <p>
      {t(`screen.welcome.previous.${day}`, { time: formatTime(date, i18n.language) })},{" "}
      {t("screen.welcome.previous.findings", { count: scan.findings })}
    </p>
  );
}
