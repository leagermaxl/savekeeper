import { useTranslation } from "react-i18next";

import type { Finding } from "../../bindings";
import { targetText } from "../../lib/results/finding";
import { OpenPath } from "../OpenPath";
import { PathText } from "../PathText";

/** Where the finding is: for every computer and on this one. */
export function Place({ finding }: { finding: Finding }) {
  const { t } = useTranslation();
  const { target, id } = finding;
  if (target.kind === "system_export") {
    return <p>{t("screen.results.details.exported")}</p>;
  }
  if (target.kind === "registry") {
    return (
      <>
        <p>{t("screen.results.details.registry")}</p>
        <FullPath path={targetText(finding)} />
      </>
    );
  }
  return (
    <>
      {/* All of it is below, with the names of this computer. */}
      <PathText path={targetText(finding)} />
      <FullPath path={target.resolved} />
      <div className="flex flex-wrap">
        <OpenPath
          target={{ kind: "finding", id }}
          label={t("screen.results.details.open")}
        />
      </div>
    </>
  );
}

function FullPath({ path }: { path: string }) {
  return <p className="font-mono text-caption wrap-anywhere select-text">{path}</p>;
}
