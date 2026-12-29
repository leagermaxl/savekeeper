import { infiniteQueryOptions } from "@tanstack/react-query";

import { commands, type FindingId } from "../bindings";

/** Files of a finding that have something in their place, by the plan `plan`. */
export function conflictsQuery(id: FindingId, plan: unknown) {
  return infiniteQueryOptions({
    queryKey: ["restore-conflicts", id, planNumber(plan)],
    queryFn: ({ pageParam }) => commands.restoreConflicts(id, pageParam, CONFLICTS),
    initialPageParam: 0,
    getNextPageParam: (page, all) =>
      page.length < CONFLICTS ? undefined : all.length * CONFLICTS,
    gcTime: 0,
  });
}
const CONFLICTS = 100;

const numbers = new WeakMap<object, number>();
let lastNumber = 0;
/** A number for a plan: the plan itself is too large for a key. */
function planNumber(plan: unknown): number {
  if (typeof plan !== "object" || plan === null) {
    return 0;
  }
  let number = numbers.get(plan);
  if (number === undefined) {
    lastNumber += 1;
    number = lastNumber;
    numbers.set(plan, number);
  }
  return number;
}
