import { useMutation } from "@tanstack/react-query";

import { commands, type OpenTarget } from "../bindings";
import { Button } from "./Button";
import { ErrorText } from "./ErrorText";

/** Shows a file or a folder of the program, or a finding, in Explorer. The path stays in Rust. */
export function OpenPath({ target, label }: { target: OpenTarget; label: string }) {
  const open = useMutation({ mutationFn: () => commands.openPath(target) });
  return (
    <>
      <Button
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
