import { useMutation } from "@tanstack/react-query";

import { commands, type OpenTarget } from "../bindings";
import { Button } from "./Button";
import { ErrorText } from "./ErrorText";

interface Props {
  target: OpenTarget;
  label: string;
  /** For screen readers, if there are several such buttons. */
  accessibleName?: string;
}

/** Shows a file, a folder or a finding in Explorer; Rust refuses paths it does not know. */
export function OpenPath({ target, label, accessibleName }: Props) {
  const open = useMutation({ mutationFn: () => commands.openPath(target) });
  return (
    <>
      <Button
        aria-label={accessibleName}
        onClick={() => {
          if (!open.isPending) {
            open.mutate();
          }
        }}
      >
        {label}
      </Button>
      {open.error && (
        <div className="mt-2 basis-full">
          <ErrorText error={open.error} />
        </div>
      )}
    </>
  );
}
