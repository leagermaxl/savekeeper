import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText, isCmdError } from "../../api/errors";
import { useChangeSetting } from "../../api/settings";
import type { SettingChange } from "../../bindings";
import { ErrorText } from "../../components/ErrorText";

/** The last change of a setting. */
export type Save = ReturnType<typeof useChangeSetting>;

/**
 * A setting that is saved when it is chosen. The choice is shown at once; if it is not saved,
 * the old value comes back.
 */
export function useChoice<T>(saved: T, change: (value: T) => SettingChange) {
  const save = useChangeSetting();
  const [asked, setAsked] = useState<{ value: T }>();
  const choose = (value: T) => {
    setAsked({ value });
    save.mutate(change(value), {
      // Only after the last one of several choices.
      onSettled: () => {
        setAsked(undefined);
      },
    });
  };
  return { value: asked ? asked.value : saved, choose, save };
}

/** How long «Saved» is shown. */
const SHOWN_MS = 2_000;

/** «Saved» beside the setting, for a moment. `note` is said instead of it. */
export function Saved({
  save,
  note,
}: {
  save: Pick<Save, "isSuccess" | "submittedAt">;
  note?: string | undefined;
}) {
  const { t } = useTranslation();
  const { isSuccess, submittedAt } = save;
  const [seen, setSeen] = useState(0);
  useEffect(() => {
    if (!isSuccess) {
      return;
    }
    const timer = setTimeout(() => {
      setSeen(submittedAt);
    }, SHOWN_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [isSuccess, submittedAt]);
  // It is always there: screen readers follow the changes inside it.
  return (
    <span role="status" className="font-normal text-text-secondary">
      {isSuccess && seen !== submittedAt && (note ?? t("screen.settings.saved"))}
    </span>
  );
}

/** Why the setting has its old value again. */
export function SaveError({ error }: { error: unknown }) {
  const { t } = useTranslation();
  if (!error) {
    return null;
  }
  // The other errors are refusals, their texts say what to do.
  const failed = isCmdError(error) && error.code === "config_save_failed";
  const text = failed
    ? t("screen.settings.save_failed", { reason: error.args["error"] ?? errorText(error) })
    : undefined;
  return (
    <div className="mt-2">
      <ErrorText error={error} text={text} />
    </div>
  );
}
