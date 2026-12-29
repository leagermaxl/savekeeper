import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";

import { setExtras } from "../../api/restore";
import type { RestorePlanDto, RestoreWifiDto } from "../../bindings";
import { Choice } from "../../components/Choice";
import { Disclosure } from "../../components/Disclosure";
import { findingTitle } from "../../lib/finding-title";
import { canAddNetworks } from "../../lib/restore/plan";
import { useRestoreStore } from "../../store/restore";

/** Wi-Fi, drivers, and what is not restored by the program. */
export function Extras({ plan }: { plan: RestorePlanDto }) {
  const { t } = useTranslation();
  const { wifi, drivers, by_hand, unsaved } = plan;
  const marks = useRestoreStore((state) => state.extras);
  // Nothing was there to save: not worth a word.
  const missing = unsaved.filter(({ reason }) => reason !== "unavailable");
  const manual = by_hand.filter(({ problem }) => problem !== "unavailable");
  if (!wifi && !drivers && missing.length === 0 && manual.length === 0) {
    return null;
  }
  return (
    <div className="flex flex-col gap-1 px-6 py-3">
      {wifi && (
        <Choice
          type="checkbox"
          label={t("screen.restore.wifi.title", { count: wifi.networks.length })}
          hint={wifiHint(t, wifi)}
          checked={marks.wifi && canAddNetworks(wifi)}
          disabled={!canAddNetworks(wifi)}
          onChange={(event) => {
            setExtras({ wifi: event.target.checked });
          }}
        />
      )}
      {drivers && (
        <Choice
          type="checkbox"
          label={t("screen.restore.drivers.title", { count: drivers.packages })}
          hint={t("screen.restore.drivers.hint")}
          checked={marks.drivers}
          onChange={(event) => {
            setExtras({ drivers: event.target.checked });
          }}
        />
      )}
      {missing.map(({ exporter_id, reason }) => (
        <p key={exporter_id} className="text-text-secondary">
          {t(`screen.restore.unsaved.what.${exporter_id}`, { defaultValue: exporter_id })}
          {" — "}
          {t(`screen.restore.unsaved.reason.${reason}`)}
        </p>
      ))}
      {manual.length > 0 && (
        <Disclosure label={t("screen.restore.by_hand.title", { count: manual.length })}>
          <p className="text-text-secondary">{t("screen.restore.by_hand.hint")}</p>
          <ul className="mt-1 flex flex-col gap-1 select-text">
            {manual.map(({ title, folder, problem }, index) => (
              <li key={index}>
                {findingTitle(t, title)}
                {folder !== null && (
                  <>
                    {" — "}
                    <span className="font-mono text-caption">{folder}</span>
                  </>
                )}
                {problem !== null && ` · ${t(`screen.restore.unsaved.reason.${problem}`)}`}
              </li>
            ))}
          </ul>
        </Disclosure>
      )}
    </div>
  );
}

/** Why not all networks are added; `undefined`: they are. */
function wifiHint(t: TFunction, { networks, adapter }: RestoreWifiDto): string | undefined {
  if (adapter === false) {
    return t("screen.restore.wifi.no_adapter");
  }
  const damaged = networks.filter((it) => it.damaged).length;
  const known = networks.filter((it) => it.exists && !it.damaged).length;
  const parts = [
    ...(known > 0 ? [t("screen.restore.wifi.known", { count: known })] : []),
    ...(damaged > 0 ? [t("screen.restore.wifi.damaged", { count: damaged })] : []),
  ];
  return parts.length > 0 ? parts.join(" · ") : undefined;
}
