import type { TFunction } from "i18next";

import { formatBytes } from "../../lib/format";
import { useResultsStore } from "../../store/results";

/** «413 findings», «5.8 GB»: the whole selection as it is now. */
export function totalsText(t: TFunction, language: string): { findings: string; size: string } {
  const { count = 0, bytes = 0 } = useResultsStore.getState().view?.numbers.totals ?? {};
  return {
    findings: t("screen.results.findings", { count }),
    size: formatBytes(bytes, language),
  };
}
