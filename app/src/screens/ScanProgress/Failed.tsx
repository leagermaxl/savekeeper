import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { START_SCAN, startScan } from "../../api/mutations";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { useTaskbarError } from "../../lib/taskbar";
import { useAppStore } from "../../store/app";
import { useScanChoice } from "../../store/scan-choice";

/** What to do after a scan that has failed. */
export function Failed() {
  const { t } = useTranslation();
  useTaskbarError(true);
  const { go, openJournal } = useAppStore.getState();
  const options = useScanChoice((state) => state.lastOptions);
  const retry = useMutation({ mutationKey: START_SCAN, mutationFn: startScan });
  return (
    <div className="mt-6">
      <div className="flex gap-2">
        {options && (
          <Button
            variant="primary"
            onClick={() => {
              if (!retry.isPending) {
                retry.mutate(options);
              }
            }}
          >
            {t("screen.scan.retry")}
          </Button>
        )}
        <Button
          data-return-focus="journal"
          onClick={() => {
            openJournal();
          }}
        >
          {t("screen.scan.open_journal")}
        </Button>
        <Button
          onClick={() => {
            go("welcome");
          }}
        >
          {t("screen.scan.to_start")}
        </Button>
      </div>
      {retry.error && (
        <div className="mt-3">
          <ErrorText error={retry.error} />
        </div>
      )}
    </div>
  );
}
