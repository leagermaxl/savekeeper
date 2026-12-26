import { useTranslation } from "react-i18next";

import { ScreenLayout } from "../components/ScreenLayout";
import { useAppStore } from "../store/app";

interface Props {
  titleKey: string;
  /** Has the screen «Back». */
  back?: boolean;
}

/** A screen that its own task has not built yet: only the title. */
export function Placeholder({ titleKey, back = false }: Props) {
  const { t } = useTranslation();
  const goBack = useAppStore((state) => state.goBack);
  return <ScreenLayout title={t(titleKey)} onBack={back ? goBack : undefined} />;
}
