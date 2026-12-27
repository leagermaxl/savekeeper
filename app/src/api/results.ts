import { queryOptions } from "@tanstack/react-query";

import { commands, type UserFindingOutcome } from "../bindings";
import { useAddFolderStore } from "../store/add-folder";
import { useResultsStore } from "../store/results";
import { queryClient } from "./queries";

/** Grows when another report is opened: an answer asked for before may be about the old one. */
let opened = 0;
/** Grows when findings are added to the open report or taken out of it. */
let edited = 0;
/** `edited` when the report in the store was asked for. */
let shown = 0;

/**
 * Brings the open report and its selection into the store. A report that is there already is
 * asked for again only after a change: it is large and belongs to its scan.
 */
async function loadResults(): Promise<string> {
  const store = useResultsStore.getState;
  for (;;) {
    // Otherwise the answer would be without the last clicks.
    await store().saved();
    const now = opened;
    const edits = edited;
    const asked = store().selected;
    const { scan_id, selected } = await commands.getSelection();
    const { view } = store();
    let report = view?.report;
    if (report?.scan_id !== scan_id || shown !== edits) {
      report = await commands.getReport(null);
      if (view && store().selected !== asked) {
        // A new report comes with the selection: the click is asked for as well.
        continue;
      }
    }
    // The report may have been changed or another one opened between the two answers, or while
    // they were on their way.
    if (report.scan_id === scan_id && now === opened && edits === edited) {
      shown = edits;
      store().load(report, selected, asked);
      return scan_id;
    }
  }
}

/** Asked again every time the screen opens. */
export const resultsQuery = queryOptions({
  queryKey: ["results"],
  queryFn: loadResults,
  gcTime: 0,
});

/**
 * Another report is open in the backend. The screen may be open at the moment: it asks for the new
 * one at once. A question that is on its way is not dropped: it asks again by itself.
 */
export function forgetResults(): void {
  opened += 1;
  useResultsStore.getState().close();
  useAddFolderStore.getState().forget();
  void askAgain();
}

/**
 * Findings were added to the open report or taken out of it. Resolves when the screen, if it is
 * open, shows them.
 */
export function reportChanged(): Promise<void> {
  edited += 1;
  return askAgain();
}

/** `sk://user-finding`: the finding gets the focus, whatever came of it. */
export function takeUserFinding(outcome: UserFindingOutcome): void {
  useAddFolderStore.getState().takeOutcome(outcome);
  if (outcome.kind === "already_included") {
    useResultsStore.getState().reveal(outcome.parent, true);
    return;
  }
  // Another finding or another selection: shown as soon as the page has them.
  useResultsStore.getState().revealAdded(outcome.id);
  void reportChanged();
}

function askAgain(): Promise<void> {
  const { queryKey } = resultsQuery;
  return queryClient.invalidateQueries({ queryKey }, { cancelRefetch: false });
}
