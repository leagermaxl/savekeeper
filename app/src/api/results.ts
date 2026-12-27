import { queryOptions } from "@tanstack/react-query";

import { commands } from "../bindings";
import { useResultsStore } from "../store/results";
import { queryClient } from "./queries";

/** Grows when another report is opened: an answer asked for before may be about the old one. */
let opened = 0;

/**
 * Brings the open report and its selection into the store. A report that is there already is not
 * asked for again: it is large and belongs to its scan.
 */
async function loadResults(): Promise<string> {
  const store = useResultsStore.getState;
  for (;;) {
    // Otherwise the answer would be without the last clicks.
    await store().saved();
    const now = opened;
    const asked = store().selected;
    const { scan_id, selected } = await commands.getSelection();
    let report = store().view?.report;
    if (report?.scan_id !== scan_id) {
      report = await commands.getReport(null);
    }
    // Another report may have been opened between the two answers, or while they were on their way.
    if (report.scan_id === scan_id && now === opened) {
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
  const { queryKey } = resultsQuery;
  void queryClient.invalidateQueries({ queryKey }, { cancelRefetch: false });
}
