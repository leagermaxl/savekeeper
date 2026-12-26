import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../api/errors";
import { commands } from "../../bindings";
import { ScreenLayout } from "../../components/ScreenLayout";
import { useAppStore } from "../../store/app";

/** «About» (SPEC-11 §4.19): so far the name and the version, the rest is T-11-12. */
export function About() {
  const { t } = useTranslation();
  const goBack = useAppStore((state) => state.goBack);
  const [version, setVersion] = useState<string>();
  const [error, setError] = useState<unknown>();

  useEffect(() => {
    commands.appInfo().then(({ info }) => {
      // `0.1.0+g1a2b3c4d`: the number is before `+`.
      setVersion(info.version.replace(/\+.*/, ""));
    }, setError);
  }, []);

  return (
    <ScreenLayout title={t("screen.about.title")} onBack={goBack}>
      <p className="text-panel font-semibold">SaveKeeper {version}</p>
      {error !== undefined && (
        <p role="alert" className="mt-2 text-danger select-text">
          {errorText(error)}
        </p>
      )}
    </ScreenLayout>
  );
}
