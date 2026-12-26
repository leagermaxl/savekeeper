import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";

import { startInfoQuery } from "../../api/queries";
import { Button } from "../../components/Button";
import { ErrorText } from "../../components/ErrorText";
import { Warning } from "../../components/Warning";

/** Whose files are searched, and whose are not (SPEC-11 FR-11-26). */
export function Profile() {
  const { t } = useTranslation();
  const { data: info, error } = useQuery(startInfoQuery);
  const [open, setOpen] = useState(false);
  const details = useId();
  return (
    <>
      {/* The line keeps its place: the button below must not move from under the mouse. */}
      <div className="min-h-5 font-semibold">
        {error ? (
          <ErrorText error={error} />
        ) : (
          info &&
          t("screen.welcome.profile", { machine: info.machine_name, user: info.user_name })
        )}
      </div>
      <p className="text-text-secondary">
        {t("screen.welcome.other_users")}{" "}
        <Button
          variant="link"
          aria-expanded={open}
          aria-controls={details}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {t("screen.welcome.more")}
        </Button>
      </p>
      <p id={details} hidden={!open} className="mt-1 text-text-secondary">
        {t("screen.welcome.other_users_how")}
      </p>
      {info?.is_elevated && (
        <div className="mt-2">
          <Warning>{t("screen.welcome.elevated")}</Warning>
        </div>
      )}
    </>
  );
}
