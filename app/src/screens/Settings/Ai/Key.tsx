import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { errorText } from "../../../api/errors";
import { checkConnection } from "../../../api/llm";
import { clearApiKey, saveApiKey } from "../../../api/settings";
import type { ApiKeyState, SettingsDto } from "../../../bindings";
import { Button } from "../../../components/Button";
import { ConfirmInline } from "../../../components/ConfirmInline";
import { ErrorText } from "../../../components/ErrorText";
import { PasswordField } from "../../../components/PasswordField";

/** The control that gets the focus after an action. */
type Focus = "field" | "change" | "delete";

/**
 * The key of the cloud AI. It works with a config file that may not be changed too. The key
 * itself is never shown, and it is not in the cache of React Query (SPEC-11 §4.8).
 */
export function Key({ settings }: { settings: SettingsDto }) {
  const { t } = useTranslation();
  const { api_key } = settings;
  const [view, setView] = useState<"state" | "field" | "question">("state");
  const [focus, setFocus] = useState<Focus>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<unknown>();
  const changeButton = useRef<HTMLButtonElement>(null);
  const deleteButton = useRef<HTMLButtonElement>(null);
  // Not `autoFocus`: the button may be there already when the focus is to go to it.
  useEffect(() => {
    if (view === "state" && focus === "change") {
      changeButton.current?.focus();
    } else if (view === "state" && focus === "delete") {
      deleteButton.current?.focus();
    }
  }, [view, focus, api_key.kind]);

  const show = (next: typeof view, control?: Focus) => {
    setView(next);
    setFocus(control);
    setError(undefined);
  };
  const save = async (key: string) => {
    if (pending) {
      return false;
    }
    setPending(true);
    try {
      const now = await saveApiKey(key);
      show("state", "change");
      void checkConnection(now);
      return true;
    } catch (reason) {
      setError(reason);
      return false;
    } finally {
      setPending(false);
    }
  };
  const remove = async () => {
    show("state", "delete");
    setPending(true);
    try {
      const { api_key: left } = await clearApiKey();
      setFocus(left.kind === "none" ? "field" : "change");
    } catch (reason) {
      setError(reason);
    } finally {
      setPending(false);
    }
  };

  if (api_key.kind === "none" || view === "field") {
    return (
      <Field
        error={error}
        focus={focus === "field"}
        onSave={save}
        onCancel={
          api_key.kind === "none"
            ? undefined
            : () => {
                show("state", "change");
              }
        }
      />
    );
  }
  return (
    <div>
      <State state={api_key} />
      {view === "question" ? (
        <div className="mt-3">
          <ConfirmInline
            question={t("screen.settings.ai.key.delete_question")}
            cancel={t("screen.settings.ai.key.keep")}
            confirm={t("screen.settings.ai.key.delete")}
            onCancel={() => {
              show("state", "delete");
            }}
            onConfirm={() => {
              void remove();
            }}
          />
        </div>
      ) : (
        <div className="mt-2 flex flex-wrap gap-2">
          <Button
            ref={changeButton}
            onClick={() => {
              show("field", "field");
            }}
          >
            {t(`screen.settings.ai.key.${api_key.kind === "stored" ? "replace" : "another"}`)}
          </Button>
          {api_key.kind === "stored" && (
            <Button
              ref={deleteButton}
              onClick={() => {
                if (!pending) {
                  show("question");
                }
              }}
            >
              {t("screen.settings.ai.key.delete")}
            </Button>
          )}
        </div>
      )}
      {error !== undefined && (
        <div className="mt-2">
          <ErrorText error={error} />
        </div>
      )}
    </div>
  );
}

/** Where the key is. */
function State({ state }: { state: Exclude<ApiKeyState, { kind: "none" }> }) {
  const { t } = useTranslation();
  return (
    <>
      <p role="status">
        <span className="font-semibold">{t("screen.settings.ai.key.title")}</span>
        {" · "}
        {state.kind === "stored"
          ? t("screen.settings.ai.key.stored")
          : t("screen.settings.ai.key.env_var", { name: state.name })}
      </p>
      {state.kind === "stored" && (
        <p className="mt-1 text-text-secondary">{t("screen.settings.key_place")}</p>
      )}
    </>
  );
}

interface FieldProps {
  error: unknown;
  /** It has appeared because of the user. */
  focus: boolean;
  /** `true` if the key is saved. */
  onSave: (key: string) => Promise<boolean>;
  /** Without it there is nothing to go back to. */
  onCancel: (() => void) | undefined;
}

function Field({ error, focus, onSave, onCancel }: FieldProps) {
  const { t } = useTranslation();
  const [key, setKey] = useState("");
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (focus) {
      input.current?.focus();
    }
  }, [focus]);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void onSave(key).then((saved) => {
          if (saved) {
            setKey("");
          }
        });
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && event.target === input.current) {
          // Not the whole screen.
          event.preventDefault();
          setKey("");
          onCancel?.();
        }
      }}
    >
      <PasswordField
        ref={input}
        label={t("screen.settings.ai.key.title")}
        value={key}
        error={error === undefined ? undefined : errorText(error)}
        onChange={setKey}
        onLeave={() => undefined}
      />
      <div className="mt-2 flex gap-2">
        <Button type="submit">{t("screen.settings.ai.key.save")}</Button>
        {onCancel && <Button onClick={onCancel}>{t("screen.common.cancel")}</Button>}
      </div>
    </form>
  );
}
