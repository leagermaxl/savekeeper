import { CircleAlert } from "lucide-react";

import { errorText } from "../api/errors";

/** Why an action has failed; screen readers say it at once. */
export function ErrorText({ error }: { error: unknown }) {
  return (
    <p role="alert" className="flex gap-2 text-danger select-text">
      <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
      <span>{errorText(error)}</span>
    </p>
  );
}
