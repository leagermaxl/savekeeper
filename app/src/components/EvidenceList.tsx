import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { Evidence, Finding } from "../bindings";
import { findingTitle } from "../lib/finding-title";
import { evidenceKind, ownEvidence } from "../lib/results/finding";
import { formatNumber } from "../lib/format";
import { Button } from "./Button";

/** Of nested findings: a large folder may have many. */
const FIRST = 5;

/** Everything that is known about a finding: its own evidence, then that of nested ones. */
export function EvidenceList({ finding }: { finding: Finding }) {
  const { t } = useTranslation();
  const [all, setAll] = useState(false);
  const own = ownEvidence(finding);
  const nested = finding.evidence.filter((it) => !own.includes(it));
  const shown = all ? nested : nested.slice(0, FIRST);
  return (
    <>
      <ul className="flex flex-col gap-3">
        {[...own, ...shown].map((it, index) => (
          <Reason key={index} evidence={it} />
        ))}
      </ul>
      {shown.length < nested.length && (
        <Button
          variant="link"
          onClick={() => {
            setAll(true);
          }}
        >
          {t("screen.results.details.more_reasons", { count: nested.length - shown.length })}
        </Button>
      )}
    </>
  );
}

function Reason({ evidence }: { evidence: Evidence }) {
  const { t, i18n } = useTranslation();
  const { message_key, message_args, source, confidence } = evidence;
  const via = message_args["via"];
  const known = [
    t(`screen.results.filters.source.${evidenceKind(source)}`),
    t("screen.results.details.confidence", {
      value: formatNumber(Math.round(confidence * 100), i18n.language),
    }),
  ];
  return (
    <li className="wrap-anywhere">
      {via !== undefined && (
        <p className="text-caption text-text-secondary">
          {t("screen.results.details.via", { title: findingTitle(t, via) })}
        </p>
      )}
      <p>{t(message_key, { ...message_args, defaultValue: message_key })}</p>
      <p className="text-caption text-text-secondary">{known.join(" · ")}</p>
    </li>
  );
}
