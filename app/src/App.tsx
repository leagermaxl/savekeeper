import { useEffect, useState } from "react";

import { isCmdError } from "./api/errors";
import { commands } from "./bindings";

/** Name and version. The screens replace it: layout in T-11-05, Welcome in T-11-06. */
export function App() {
  const [version, setVersion] = useState<string>();
  const [error, setError] = useState<string>();

  useEffect(() => {
    commands.appInfo().then(
      ({ info }) => {
        // `0.1.0+g1a2b3c4d`: the number is before `+` (SPEC-11 §4.19).
        setVersion(info.version.replace(/\+.*/, ""));
      },
      (reason: unknown) => {
        setError(isCmdError(reason) ? reason.code : String(reason));
      },
    );
  }, []);

  return (
    <main className="p-6">
      <h1 className="cursor-default text-xl font-semibold select-none">SaveKeeper {version}</h1>
      {error !== undefined && (
        <p role="alert" className="mt-2 font-mono text-sm">
          {error}
        </p>
      )}
    </main>
  );
}
