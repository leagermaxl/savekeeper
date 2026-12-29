import { Dialog } from "radix-ui";
import { useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { isCmdError } from "../api/errors";
import { commands, type CloudConfirmationDto } from "../bindings";
import { formatBytes, formatDollars } from "../lib/format";
import { useCloudStore } from "../store/cloud";
import { useToastStore } from "../store/toast";
import { Button } from "./Button";
import { Choice } from "./Choice";
import { CopyField } from "./CopyField";
import { Disclosure } from "./Disclosure";
import { Warning } from "./Warning";

/** Below this the price is not worth its digits. */
const CENT = 0.01;

/** Whether the scan may send data to an AI outside of this computer (SPEC-11 §4.12). */
export function CloudQuestion() {
  const question = useCloudStore((state) => state.question);
  return question && <Question key={question.job} question={question} />;
}

function Question({ question }: { question: CloudConfirmationDto }) {
  const { t, i18n } = useTranslation();
  const [remember, setRemember] = useState(false);
  const safe = useRef<HTMLButtonElement>(null);
  const before = useRef<Element | null>(null);
  const { provider, model, host, item_count, peek_count, total_bytes, sample } = question;

  const answer = async (send: boolean) => {
    // At once: a second click must not answer again.
    useCloudStore.getState().close();
    try {
      await commands.answerCloudConfirmation(question.job, send, send && remember);
    } catch (error) {
      // The scan has been stopped meanwhile.
      if (!isCmdError(error) || error.code !== "not_pending") {
        useToastStore.getState().showFailure(t("screen.cloud_confirm.remember_failed"), error);
      }
    }
  };
  const decline = () => {
    void answer(false);
  };
  return (
    <Dialog.Root open onOpenChange={decline}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-30 bg-bg/80" />
        <Dialog.Content
          className="fixed top-1/2 left-1/2 z-30 max-h-[calc(100%-2rem)] w-[calc(100%-2rem)] max-w-160 -translate-1/2 overflow-y-auto rounded-panel border border-border bg-surface p-6 shadow-lg"
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            before.current = document.activeElement;
            safe.current?.focus();
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            returnFocus(before.current);
          }}
          onInteractOutside={(event) => {
            event.preventDefault();
          }}
        >
          <Dialog.Title className="text-panel font-semibold">
            {t("screen.cloud_confirm.title")}
          </Dialog.Title>
          <Dialog.Description className="mt-2">
            {t("screen.cloud_confirm.purpose", { count: item_count })}
          </Dialog.Description>
          <dl className="mt-4 grid grid-cols-[auto_1fr] gap-x-6 gap-y-2">
            <Line name={t("screen.cloud_confirm.to")}>
              <span className="wrap-anywhere select-text">
                {t(`llm.provider.${provider}`, { defaultValue: provider })} · {model} · {host}
              </span>
            </Line>
            <Line name={t("screen.cloud_confirm.sent_title")}>{t("screen.cloud_confirm.sent")}</Line>
            <Line name={t("screen.cloud_confirm.not_sent_title")}>
              {t("screen.cloud_confirm.not_sent")}
            </Line>
            <Line name={t("screen.cloud_confirm.size_title")}>
              {t("screen.cloud_confirm.size", {
                size: formatBytes(total_bytes, i18n.language),
                cost: costText(question.est_cost_usd),
              })}
            </Line>
          </dl>
          {peek_count > 0 && (
            <div className="mt-4">
              <Warning>{t("screen.cloud_confirm.peek_warning", { count: peek_count })}</Warning>
            </div>
          )}
          <div className="mt-4">
            <Disclosure label={t("screen.cloud_confirm.show_sample")}>
              <CopyField
                rows={10}
                label={t("screen.cloud_confirm.sample")}
                text={JSON.stringify(sample, null, 2)}
              />
            </Disclosure>
          </div>
          {question.can_remember && (
            <div className="mt-4">
              <Choice
                type="checkbox"
                label={t("screen.cloud_confirm.remember")}
                checked={remember}
                onChange={() => {
                  setRemember(!remember);
                }}
              />
            </div>
          )}
          <div className="mt-6 flex justify-end gap-2">
            <Button ref={safe} onClick={decline}>
              {t("screen.cloud_confirm.decline")}
            </Button>
            <Button
              onClick={() => {
                void answer(true);
              }}
            >
              {t("screen.cloud_confirm.send")}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );

  function costText(usd: number | null): string {
    if (usd === null) {
      return t("screen.cloud_confirm.cost_unknown");
    }
    return usd < CENT
      ? t("screen.cloud_confirm.cost_below", { cost: formatDollars(CENT, i18n.language) })
      : t("screen.cloud_confirm.cost", { cost: formatDollars(usd, i18n.language) });
  }
}

/** Back to where the focus was, or to the title of the screen that is there now. */
function returnFocus(before: Element | null) {
  if (document.activeElement !== document.body && document.activeElement !== null) {
    // A new screen has taken it.
    return;
  }
  if (before instanceof HTMLElement && before !== document.body && before.isConnected) {
    before.focus();
  }
  if (document.activeElement === document.body) {
    document.querySelector<HTMLElement>("h1")?.focus();
  }
}

function Line({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="contents">
      <dt className="text-text-secondary">{name}</dt>
      <dd>{children}</dd>
    </div>
  );
}
