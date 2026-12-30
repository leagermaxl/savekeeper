import { useTranslation } from "react-i18next";

import { setFolder, setStrategyOf } from "../../api/restore";
import { Button } from "../../components/Button";
import { PanelFrame, Section } from "../../components/DetailsPanel/Frame";
import { formatBytes } from "../../lib/format";
import { rowText } from "../../lib/restore/row-text";
import type { RestoreGroup, RestoreItem } from "../../lib/restore/tree";
import { useRestoreStore } from "../../store/restore";
import { useRestoreView, type RestoreView } from "../../store/restore-view";
import { Conflicts } from "./Conflicts";
import { pickPlace } from "./pick";
import { StrategySelect } from "./StrategySelect";

/** Everything about the row with the focus. */
export function Details({ view }: { view: RestoreView }) {
  const { t } = useTranslation();
  const focused = useRestoreView((state) => state.focused);
  const { closeDetails } = useRestoreView.getState();
  const { items, groups } = view.tree;
  const item = items.find(({ key }) => key === focused);
  const group = groups.find(({ key }) => key === focused);
  return (
    <PanelFrame
      title={(item ?? group)?.title ?? t("screen.results.details.title")}
      kind={item && <Kind item={item} />}
      shown={focused}
      onClose={closeDetails}
    >
      {item ? <Finding key={item.key} item={item} /> : <Group group={group} view={view} />}
    </PanelFrame>
  );
}

function Kind({ item: { finding } }: { item: RestoreItem }) {
  const { t } = useTranslation();
  const parts = [t(`category.${finding.category}`), ...(finding.app === null ? [] : [finding.app])];
  return <p className="text-caption text-text-secondary">{parts.join(" · ")}</p>;
}

function Group({ group, view }: { group: RestoreGroup | undefined; view: RestoreView }) {
  const { t, i18n } = useTranslation();
  const numbers = group && view.numbers[group.index];
  return (
    <div className="flex flex-col gap-2 p-4">
      {numbers && (
        <p className="tabular-nums">
          {[
            t("screen.results.findings", { count: numbers.all }),
            formatBytes(numbers.bytes, i18n.language),
          ].join(" · ")}
        </p>
      )}
      <p className="text-text-secondary">{t("screen.restore.details.choose")}</p>
    </div>
  );
}

function Finding({ item }: { item: RestoreItem }) {
  const { t } = useTranslation();
  const { key, finding } = item;
  const { target, registry, is_registry, conflicts, actions } = finding;
  const moved = useRestoreStore(
    ({ choice }) => choice.folders.has(key) || choice.desktop.has(key),
  );
  const common = useRestoreStore((state) => state.choice.strategy);
  const own = useRestoreStore((state) => state.choice.strategies.get(key));
  const place = registry?.key ?? target;
  return (
    <div className="flex flex-col divide-y divide-border">
      <Section title={t("screen.restore.details.where")}>
        {place !== null && (
          <p className="font-mono text-caption wrap-anywhere select-text">{place}</p>
        )}
        <p>{rowText(t, finding)}</p>
        {actions.links > 0 && <p>{t("screen.restore.details.links", { count: actions.links })}</p>}
        {!is_registry && (
          <div className="flex flex-wrap gap-2">
            <Button
              onClick={() => {
                void pickPlace(item);
              }}
            >
              {t("screen.restore.place.other")}
            </Button>
            {moved && (
              <Button
                onClick={(event) => {
                  // It goes away: the button beside it stays.
                  (event.currentTarget.previousElementSibling as HTMLElement | null)?.focus();
                  setFolder(key, undefined);
                }}
              >
                {t("screen.restore.place.former")}
              </Button>
            )}
          </div>
        )}
      </Section>
      {!is_registry && (
        <Section title={t("screen.restore.details.existing")}>
          <StrategySelect
            value={own}
            common={common}
            onChange={(strategy) => {
              setStrategyOf(key, strategy);
            }}
          />
          {conflicts + actions.identical.files > 0 ? (
            <Conflicts item={item} />
          ) : (
            <p className="text-text-secondary">{t("screen.restore.details.no_existing")}</p>
          )}
        </Section>
      )}
    </div>
  );
}
