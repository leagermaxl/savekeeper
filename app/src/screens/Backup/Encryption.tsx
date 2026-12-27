import { forwardRef, useId, useImperativeHandle, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../../components/Button";
import { Choice } from "../../components/Choice";
import { PasswordField } from "../../components/PasswordField";
import { Warning } from "../../components/Warning";
import { lengthOf, MIN_PASSWORD, strength } from "./strength";

export interface PasswordCheck {
  /** The password, or `null` after showing what is wrong and taking the focus there. */
  check: () => string | null;
  /** Empties the fields: the password has been used. */
  clear: () => void;
}

interface Props {
  /** Only a ZIP can be encrypted. */
  zip: boolean;
  on: boolean;
  /** Number of selected findings with keys, passwords and the like. */
  sensitive: number;
  password: RefObject<PasswordCheck>;
  onChange: (on: boolean) => void;
  /** Back from a folder to an encrypted ZIP. */
  onRestore: () => void;
}

/** «Encrypt with a password» with everything the user must know about it (SPEC-11 §4.5). */
export function Encryption({ zip, on, sensitive, password, onChange, onRestore }: Props) {
  const { t } = useTranslation();
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  return (
    <div ref={box}>
      <Choice
        type="checkbox"
        label={t("screen.backup.encryption.on")}
        hint={
          sensitive > 0 ? t("screen.backup.encryption.sensitive", { count: sensitive }) : undefined
        }
        checked={on}
        disabled={!zip}
        aria-describedby={on ? undefined : id}
        onChange={(event) => {
          onChange(event.target.checked);
        }}
      />
      {on ? (
        <Passwords ref={password} />
      ) : (
        <div id={id} className="ml-6 flex flex-col items-start gap-2">
          {!zip && <p>{t("screen.backup.encryption.only_zip")}</p>}
          {sensitive > 0 && <Warning>{t("screen.backup.encryption.recommended")}</Warning>}
          {!zip && sensitive > 0 && (
            <Button
              onClick={() => {
                onRestore();
                // The button goes away. The box can take the focus only when it is on again.
                requestAnimationFrame(() => {
                  box.current?.querySelector("input")?.focus();
                });
              }}
            >
              {t("screen.backup.encryption.restore")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

const NOT_CHECKED = { password: false, repeat: false };

/**
 * The password lives only in the state of this component: without encryption and after leaving
 * the screen it is gone (SPEC-11 §4.8).
 */
const Passwords = forwardRef<PasswordCheck>(function Passwords(_, ref) {
  const { t } = useTranslation();
  const [password, setPassword] = useState("");
  const [repeat, setRepeat] = useState("");
  /** Fields whose mistakes are shown: not while the user is typing. */
  const [checked, setChecked] = useState(NOT_CHECKED);
  const passwordField = useRef<HTMLInputElement>(null);
  const repeatField = useRef<HTMLInputElement>(null);
  const level = useId();

  const short = lengthOf(password) < MIN_PASSWORD;
  const different = password !== repeat;
  useImperativeHandle(ref, () => ({
    check: () => {
      setChecked({ password: true, repeat: true });
      if (short || different) {
        (short ? passwordField : repeatField).current?.focus();
        return null;
      }
      return password;
    },
    clear: () => {
      setPassword("");
      setRepeat("");
      setChecked(NOT_CHECKED);
    },
  }));

  const guess = strength(password);
  return (
    <div className="mt-2 ml-6 flex flex-col gap-2">
      <div className="flex flex-wrap items-start gap-x-4 gap-y-1">
        <PasswordField
          ref={passwordField}
          label={t("screen.backup.encryption.password")}
          value={password}
          error={
            checked.password && short
              ? t("screen.backup.encryption.too_short", { min: MIN_PASSWORD })
              : undefined
          }
          describedBy={password === "" ? undefined : level}
          onChange={(value) => {
            setPassword(value);
            setChecked(NOT_CHECKED);
          }}
          onLeave={() => {
            // An empty field is only a mistake when the backup is to start.
            setChecked((it) => ({
              password: it.password || password !== "",
              repeat: it.repeat || repeat !== "",
            }));
          }}
        />
        {password !== "" && (
          <p id={level} className="flex min-h-8 items-center gap-2">
            {t("screen.backup.encryption.strength", {
              level: t(`screen.backup.encryption.level.${String(guess)}`),
            })}
            <span aria-hidden className="flex gap-0.5">
              {[1, 2, 3, 4].map((step) => (
                <span
                  key={step}
                  className={`h-2 w-4 border border-control ${step <= guess ? "bg-control" : ""}`}
                />
              ))}
            </span>
          </p>
        )}
      </div>
      <PasswordField
        ref={repeatField}
        label={t("screen.backup.encryption.repeat")}
        value={repeat}
        error={
          checked.repeat && different ? t("screen.backup.encryption.different") : undefined
        }
        onChange={(value) => {
          setRepeat(value);
          setChecked((it) => ({ ...it, repeat: false }));
        }}
        onLeave={() => {
          setChecked((it) => ({ ...it, repeat: it.repeat || repeat !== "" }));
        }}
      />
      <Warning>{t("screen.backup.encryption.lost_password")}</Warning>
      <p>{t("screen.backup.encryption.store_elsewhere")}</p>
      <p>{t("screen.backup.encryption.temp_copy")}</p>
    </div>
  );
});
