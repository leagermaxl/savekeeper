import { forwardRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { PasswordField } from "../../components/PasswordField";

interface Props {
  value: string;
  error: unknown;
  /** The password is being tried. */
  disabled: boolean;
  onChange: (value: string) => void;
  onEnter: () => void;
}

/** The password of the chosen backup. After a wrong one it stays: it may be a typo. */
export const OpenPassword = forwardRef<HTMLInputElement, Props>(function OpenPassword(
  { value, error, disabled, onChange, onEnter },
  ref,
) {
  const { t } = useTranslation();
  const [visible, setVisible] = useState(false);
  return (
    <div
      className="my-1"
      onKeyDown={(event) => {
        if (event.key === "Enter" && event.target instanceof HTMLInputElement) {
          event.preventDefault();
          onEnter();
        }
      }}
    >
      <PasswordField
        ref={ref}
        known
        visible={visible}
        label={t("screen.restore.choose.password")}
        value={value}
        error={error}
        onChange={(password) => {
          if (!disabled) {
            onChange(password);
          }
        }}
      >
        <Button
          aria-pressed={visible}
          onClick={() => {
            setVisible(!visible);
          }}
        >
          {t("screen.restore.choose.show")}
        </Button>
      </PasswordField>
    </div>
  );
});
