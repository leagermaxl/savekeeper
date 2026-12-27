import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import { ignoreUnknown } from "../../api/user-finding";
import type { Item } from "../../lib/results/tree";
import { Button } from "../Button";
import { ConfirmInline } from "../ConfirmInline";

/** «Ignore» of an unknown folder, with a question (SPEC-11 §4.13). */
export function Ignore({ item }: { item: Item }) {
  const { t } = useTranslation();
  // `undefined`: the user has not been asked yet.
  const [asking, setAsking] = useState<boolean>();
  const ignore = useMutation({ mutationFn: () => ignoreUnknown(item.key) });
  const inside = countParts(item);
  const question = [
    t("screen.results.ignore.question"),
    ...(inside > 0 ? [t("screen.results.ignore.nested", { count: inside })] : []),
  ];
  if (asking) {
    return (
      <ConfirmInline
        question={question.join(" ")}
        cancel={t("screen.common.cancel")}
        confirm={t("screen.results.ignore.confirm")}
        onCancel={() => {
          setAsking(false);
        }}
        onConfirm={() => {
          setAsking(false);
          ignore.mutate();
        }}
      />
    );
  }
  return (
    <div>
      <Button
        // The focus comes back from the question.
        autoFocus={asking === false}
        aria-disabled={ignore.isPending || undefined}
        onClick={() => {
          if (!ignore.isPending) {
            setAsking(true);
          }
        }}
      >
        {t("screen.results.ignore.button")}
      </Button>
    </div>
  );
}

function countParts({ parts }: Item): number {
  return parts.reduce((sum, part) => sum + 1 + countParts(part), 0);
}
