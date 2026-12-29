import { useTranslation } from "react-i18next";

import { ScreenLayout } from "../components/ScreenLayout";
import { useAppStore } from "../store/app";

interface Props {
  titleKey: string;
  /** Has the screen «Back». */
  back?: boolean;
  /** «Back» leads somewhere else than to the screen before. */
  onBack?: () => void;
}

/** A screen that its own task has not built yet: only the title. */
export function Placeholder({ titleKey, back = false, onBack }: Props) {
  const { t } = useTranslation();
  const goBack = useAppStore((state) => state.goBack);
  return <ScreenLayout title={t(titleKey)} onBack={onBack ?? (back ? goBack : undefined)} />;
}
