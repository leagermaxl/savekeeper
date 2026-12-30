import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { installPrograms } from "../../api/restore";
import type {
  ManualProgramDto,
  RestorePackageDto,
  RestorePlanDto,
  RestoreProgramsDto,
} from "../../bindings";
import { Button } from "../../components/Button";
import { ConfirmInline } from "../../components/ConfirmInline";
import { Disclosure } from "../../components/Disclosure";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";
import { useKeptFocus } from "../../lib/keep-focus";
import { missingApps } from "../../lib/restore/plan";
import { isThere, useRestoreStore } from "../../store/restore";
import { InstallResult, useInstallStatus } from "./InstallResult";
import { InstallState } from "./InstallState";
import { ProgramPicker } from "./ProgramPicker";
import { namesText } from "./texts";

interface Props {
  programs: RestoreProgramsDto;
  plan: RestorePlanDto;
}

/** «Programs first»: without them their settings have no place. */
export function Programs({ programs, plan }: Props) {
  const { t } = useTranslation();
  const { packages, manual, damaged, manual_damaged, winget } = programs;
  const heading = useRef<HTMLHeadingElement>(null);
  const installing = useRestoreStore((state) => state.installing !== undefined);
  const installError = useRestoreStore((state) => state.installError);
  useKeptFocus(heading, installing);
  const status = useInstallStatus();
  const apps = missingApps(plan);
  return (
    <section className="border-b border-border px-6 py-3">
      <h2 ref={heading} tabIndex={-1} className="font-semibold outline-none">
        {t("screen.restore.programs.title")}
      </h2>
      <p role="status" className="empty:hidden">
        {status}
      </p>
      {installing ? (
        <InstallState />
      ) : (
        <>
          <InstallResult />
          {installError !== undefined && <ErrorText error={installError} />}
          {(packages.length > 0 || manual.length > 0) && (
            <p>
              {apps.length > 0
                ? t("screen.restore.programs.needed", { names: namesText(t, apps) })
                : t("screen.restore.programs.optional")}
            </p>
          )}
          {damaged && <Warning>{t("error.restore_programs_damaged")}</Warning>}
          {packages.length > 0 &&
            (winget === "missing" || winget === "outdated" ? (
              <>
                <Warning>
                  {t(
                    winget === "missing"
                      ? "screen.restore.programs.no_winget"
                      : "error.winget_outdated",
                  )}
                </Warning>
                <Disclosure
                  label={t("screen.restore.programs.list", { count: packages.length })}
                >
                  <PackageNames packages={packages} />
                </Disclosure>
              </>
            ) : (
              <Winget packages={packages} total={packages.length + manual.length} />
            ))}
          {manual_damaged && <Warning>{t("screen.restore.programs.manual_damaged")}</Warning>}
          {manual.length > 0 && (
            <Disclosure label={t("screen.restore.programs.manual", { count: manual.length })}>
              <ManualNames programs={manual} />
            </Disclosure>
          )}
        </>
      )}
    </section>
  );
}

/** What winget can install, and the buttons for it. */
function Winget({ packages, total }: { packages: RestorePackageDto[]; total: number }) {
  const { t } = useTranslation();
  const [picking, setPicking] = useState(false);
  const [asking, setAsking] = useState(false);
  const install = useRef<HTMLButtonElement>(null);
  const marks = useRestoreStore((state) => state.extras.programs);
  useRestoreStore((state) => state.arrived);
  useKeptFocus(install, asking);

  const chosen = packages.filter((it) => marks[it.id] ?? !isThere(it));
  const count = chosen.length;
  if (packages.every(isThere) && !picking && count === 0) {
    return <p>{t("screen.restore.programs.all_there")}</p>;
  }
  return (
    <>
      <div className="mt-1 flex flex-wrap items-center gap-3">
        <p className="mr-auto tabular-nums">
          {t("screen.restore.programs.in_winget", { count: packages.length, total })}
        </p>
        {asking && count > 0 ? (
          <ConfirmInline
            question={t("screen.restore.programs.question", { count })}
            cancel={t("screen.common.cancel")}
            confirm={t("screen.restore.programs.confirm")}
            onCancel={() => {
              setAsking(false);
            }}
            onConfirm={() => {
              setAsking(false);
              void installPrograms(chosen.map(({ id }) => id));
            }}
          />
        ) : (
          <>
            <span className="text-text-secondary tabular-nums">
              {t("screen.restore.programs.chosen", { count })}
            </span>
            <Button
              aria-expanded={picking}
              onClick={() => {
                setPicking(!picking);
              }}
            >
              {t(`screen.restore.programs.${picking ? "collapse" : "choose"}`)}
            </Button>
            <Button
              ref={install}
              aria-disabled={count === 0 || undefined}
              title={count === 0 ? t("screen.restore.programs.none_chosen") : undefined}
              onClick={() => {
                setAsking(count > 0);
              }}
            >
              {t("screen.restore.programs.install")}
            </Button>
          </>
        )}
      </div>
      {picking && !asking && <ProgramPicker packages={packages} chosen={chosen} />}
    </>
  );
}

/** For the user who has to install them: what is here already is said. */
function PackageNames({ packages }: { packages: RestorePackageDto[] }) {
  const { t } = useTranslation();
  return (
    <ul className="flex flex-col select-text">
      {packages.map((it) => (
        <li key={it.id}>
          {it.id}
          {isThere(it) && (
            <span className="text-text-secondary"> · {t("screen.restore.programs.there")}</span>
          )}
        </li>
      ))}
    </ul>
  );
}

function ManualNames({ programs }: { programs: ManualProgramDto[] }) {
  return (
    <ul className="flex flex-col select-text">
      {programs.map(({ name, publisher, version }, index) => (
        <li key={index}>
          {name}
          <span className="text-text-secondary">
            {[version, publisher].filter(Boolean).map((it) => ` · ${String(it)}`)}
          </span>
        </li>
      ))}
    </ul>
  );
}
