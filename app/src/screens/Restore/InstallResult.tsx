import { useTranslation } from "react-i18next";

import type { InstalledProgramDto } from "../../bindings";
import { Disclosure } from "../../components/Disclosure";
import { ErrorText } from "../../components/ErrorText";
import { useRestoreStore } from "../../store/restore";

/** What screen readers hear about the installation; the result waits for the plan after it. */
export function useInstallStatus(): string | undefined {
  const { t } = useTranslation();
  const installing = useRestoreStore((state) => state.installing !== undefined);
  const installed = useRestoreStore((state) => state.installed);
  const gained = useRestoreStore((state) => state.gained);
  const waits = useRestoreStore(
    ({ lacking, planError }) => lacking !== undefined && planError === undefined,
  );
  if (installing) {
    return t("screen.restore.programs.running");
  }
  if (!installed) {
    return undefined;
  }
  if (waits) {
    return t("screen.restore.what.planning");
  }
  const text = t(`screen.restore.programs.outcome.${installed.outcome}`, {
    installed: installed.installed,
    total: installed.programs.length,
  });
  return gained > 0 ? `${text} ${t("screen.restore.programs.gained", { count: gained })}` : text;
}

/** Why some programs are not there after the installation. */
export function InstallResult() {
  const { t } = useTranslation();
  const installed = useRestoreStore((state) => state.installed);
  if (!installed) {
    return null;
  }
  const failed = installed.programs.filter(
    ({ result }) => result !== "installed" && result !== "already_installed",
  );
  return (
    <>
      {installed.error && <ErrorText error={installed.error} />}
      {failed.length > 0 && (
        <Disclosure label={t("screen.restore.programs.not_installed", { count: failed.length })}>
          <ul className="flex flex-col select-text">
            {failed.map((it) => (
              <NotInstalled key={it.id} program={it} />
            ))}
          </ul>
        </Disclosure>
      )}
    </>
  );
}

function NotInstalled({ program }: { program: InstalledProgramDto }) {
  const { t } = useTranslation();
  const { id, result, code, message } = program;
  const parts = [t(`screen.restore.programs.result.${result}`), message, code];
  return (
    <li>
      {id}
      <span className="text-text-secondary">
        {parts.filter(Boolean).map((it) => ` · ${String(it)}`)}
      </span>
    </li>
  );
}
