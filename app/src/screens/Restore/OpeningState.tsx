import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { commands } from "../../bindings";
import { BusyBar } from "../../components/BusyBar";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import type { Opening } from "../../store/restore";

interface Props {
  opening: Opening;
  encrypted: boolean;
}

/** The backup is being opened: nobody knows how long that takes. */
export function OpeningState({ opening: { job }, encrypted }: Props) {
  const { t } = useTranslation();
  const stop = useMutation({ mutationFn: (id: string) => commands.cancelJob(id) });
  const text = t(`screen.restore.choose.${encrypted ? "decrypting" : "opening"}`);
  return (
    <>
      <BusyBar label={text} />
      <span role="status">{text}</span>
      <Button
        aria-disabled={job === undefined || undefined}
        onClick={() => {
          if (job !== undefined && !stop.isPending) {
            stop.mutate(job);
          }
        }}
      >
        {t("screen.common.cancel")}
      </Button>
      {stop.error && <ErrorText error={stop.error} />}
    </>
  );
}
