import { useMutation } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { commands } from "../bindings";
import { useAppStore } from "../store/app";
import { Button } from "./Button";
import { ConfirmInline } from "./ConfirmInline";
import { ErrorText } from "./ErrorText";

interface Props {
  label: string;
  question: string;
  keepGoing: string;
  confirm: string;
  stopping: string;
  /** It is being stopped, whoever has asked for it. */
  stopped?: boolean;
  /** It is too late to stop: this text comes instead of everything else. */
  late?: string;
}

/** «Stop» with a question. The job goes on until the answer (SPEC-11 FR-11-33). */
export function StopJob(props: Props) {
  const { label, question, keepGoing, confirm, stopping, stopped = false, late } = props;
  const job = useAppStore((state) => state.activeJob?.id);
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const stop = useMutation({ mutationFn: (id: string) => commands.cancelJob(id) });

  if (late !== undefined) {
    return <Instead key="late" text={late} />;
  }
  if (stopped || stop.isPending || stop.isSuccess) {
    return <Instead key="stopping" text={stopping} />;
  }
  if (asking) {
    return (
      <ConfirmInline
        question={question}
        cancel={keepGoing}
        confirm={confirm}
        onCancel={() => {
          setAsking(false);
        }}
        onConfirm={() => {
          setAsking(false);
          if (job !== undefined) {
            stop.mutate(job);
          }
        }}
      />
    );
  }
  return (
    <>
      <Button
        // The focus comes back from the question.
        autoFocus={asking === false}
        onClick={() => {
          setAsking(true);
        }}
      >
        {label}
      </Button>
      {stop.error && (
        <div className="mt-3">
          <ErrorText error={stop.error} />
        </div>
      )}
    </>
  );
}

/** Instead of the buttons, with their focus if they had it. */
function Instead({ text }: { text: string }) {
  const line = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (document.activeElement === document.body) {
      line.current?.focus();
    }
  }, []);
  return (
    <p ref={line} tabIndex={-1} className="outline-none">
      {text}
    </p>
  );
}
