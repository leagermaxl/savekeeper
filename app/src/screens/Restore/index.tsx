import { backToPlan } from "../../api/restore";
import { useRestoreStore } from "../../store/restore";
import { Placeholder } from "../Placeholder";
import { ChooseBackup } from "./ChooseBackup";
import { WhatReturns } from "./WhatReturns";

/** «Restore» (SPEC-13 §4.7). Every step is a screen of its own: its title gets the focus. */
export function Restore() {
  const isOpen = useRestoreStore((state) => state.backup !== undefined);
  const started = useRestoreStore((state) => state.started);
  if (!isOpen) {
    return <ChooseBackup />;
  }
  return started ? <NotYet /> : <WhatReturns />;
}

/** Instead of the steps 3 and 4, which T-13-12 builds. Nothing is changed. */
function NotYet() {
  return <Placeholder titleKey="screen.restore.running.title" onBack={backToPlan} />;
}
