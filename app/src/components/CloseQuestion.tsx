import { useMutation } from "@tanstack/react-query";
import { AlertDialog } from "radix-ui";
import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { commands, type CloseKind } from "../bindings";
import { useCloseStore } from "../store/close";
import { Button } from "./Button";
import { ErrorText } from "./ErrorText";

/** Asks before the window is closed during a scan or a backup, over any screen (SPEC-11 §4.18). */
export function CloseQuestion() {
  const kind = useCloseStore((state) => state.kind);
  return kind && <Question kind={kind} />;
}

function Question({ kind }: { kind: CloseKind }) {
  const { t } = useTranslation();
  const { asked, close } = useCloseStore();
  // If the program is still here after the answer, the job has ended first.
  const confirm = useMutation({ mutationFn: commands.confirmClose, onSuccess: close });
  const before = useRef<Element | null>(null);

  // Every time: the user presses the cross again if the page seems to hang.
  useEffect(() => {
    commands.closeRequestShown().catch((error: unknown) => {
      // Then a system dialog asks too.
      console.error(error);
    });
  }, [asked]);

  return (
    <AlertDialog.Root
      open
      onOpenChange={(open) => {
        // «Stop and close» can not be taken back.
        if (!open && !confirm.isPending) {
          close();
        }
      }}
    >
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-40 bg-text/40" />
        <AlertDialog.Content
          className="fixed top-1/2 left-1/2 z-50 w-120 max-h-[calc(100%-2rem)] max-w-[calc(100vw-3rem)] -translate-1/2 overflow-y-auto rounded-panel border border-border bg-surface p-6 shadow-lg"
          onOpenAutoFocus={() => {
            before.current = document.activeElement;
          }}
          onCloseAutoFocus={(event) => {
            // The dialog has no button that opens it: the focus returns to where it was.
            event.preventDefault();
            if (document.activeElement === document.body && before.current instanceof HTMLElement) {
              before.current.focus();
            }
          }}
        >
          <AlertDialog.Title className="text-panel font-semibold">
            {t(`screen.close.${kind}_title`)}
          </AlertDialog.Title>
          <AlertDialog.Description className="mt-2">
            {t(`screen.close.${kind}_text`)}
          </AlertDialog.Description>
          {confirm.error && (
            <div className="mt-3">
              <ErrorText error={confirm.error} inDialog />
            </div>
          )}
          <div className="mt-6 flex justify-end gap-2">
            {/* The safe answer: it gets the focus, Esc means the same. */}
            <AlertDialog.Cancel asChild>
              <Button aria-disabled={confirm.isPending}>{t(`screen.close.keep_${kind}`)}</Button>
            </AlertDialog.Cancel>
            <Button
              aria-disabled={confirm.isPending}
              onClick={() => {
                if (!confirm.isPending) {
                  confirm.mutate();
                }
              }}
            >
              {t("screen.close.close")}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
