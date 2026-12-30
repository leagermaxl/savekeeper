import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { closeBackup, planAfterReturn, planSoon } from "../../api/restore";
import type { OpenedBackupDto } from "../../bindings";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { ScreenLayout } from "../../components/ScreenLayout";
import { formatDay } from "../../lib/format";
import { useWindowReturn } from "../../lib/window-focus";
import { useRestoreStore } from "../../store/restore";
import { useRestoreView } from "../../store/restore-view";
import { Extras } from "./Extras";
import { Facts } from "./Facts";
import { Files } from "./Files";
import { Footer } from "./Footer";
import { InstallState } from "./InstallState";
import { Programs } from "./Programs";

/** Step 2: what comes back and where to. Only «Install programs» changes the computer. */
export function WhatReturns() {
  const { t } = useTranslation();
  const plan = useRestoreStore((state) => state.plan);
  const view = useRestoreView((state) => state.view);
  const installing = useRestoreStore((state) => state.installing !== undefined);
  useWindowReturn(planAfterReturn);
  return (
    <ScreenLayout
      fill
      title={t("screen.restore.what.title")}
      subtitle={<Subtitle />}
      backLabel={t("screen.restore.what.other_backup")}
      backOff={installing ? t("screen.restore.programs.wait") : undefined}
      onBack={closeBackup}
      footer={<Footer />}
    >
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        {plan && view ? (
          <>
            <Facts plan={plan} />
            {plan.programs && <Programs programs={plan.programs} plan={plan} />}
            {plan.findings.length > 0 && <Files view={view} />}
            <Extras plan={plan} />
          </>
        ) : (
          <div className="p-6">{installing ? <InstallState /> : <NoPlan />}</div>
        )}
      </div>
    </ScreenLayout>
  );
}

function Subtitle() {
  const { t, i18n } = useTranslation();
  const backup = useRestoreStore((state) => state.backup);
  const installs = useRestoreStore(
    ({ installing, installStarted }) => installing !== undefined || installStarted,
  );
  const { finished_at, machine } = backup as OpenedBackupDto;
  const from = t("screen.restore.what.from", {
    date: formatDay(new Date(finished_at), i18n.language),
    machine,
  });
  return (
    <>
      {from}
      {!installs && ` ${t("screen.restore.what.unchanged")}`}
    </>
  );
}

/** Most plans are there at once: a text that only flashes says nothing. */
const LATE_MS = 300;

/** The first plan is being made, or could not be. */
function NoPlan() {
  const { t } = useTranslation();
  const error = useRestoreStore((state) => state.planError);
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => {
      setLate(true);
    }, LATE_MS);
    return () => {
      clearTimeout(timer);
    };
  }, []);
  if (error !== undefined) {
    return (
      <div className="flex flex-col items-start gap-3">
        <ErrorText error={error} />
        <Button
          onClick={() => {
            planSoon(0);
          }}
        >
          {t("screen.restore.what.retry")}
        </Button>
      </div>
    );
  }
  return (
    <p role="status">
      {late && t("screen.restore.what.planning")}
    </p>
  );
}
