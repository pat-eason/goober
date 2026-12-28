// What a suggested change would make of the text. The engine does it when the user
// takes it, and this only shows it before.

import type { PlanDocumentProposedEdit } from "@goober/protocol";

type Edit = Pick<PlanDocumentProposedEdit, "old" | "new">;

/** With all of them made. Undefined when one of them has no place in it any more. */
export function withEdits(
  text: string,
  edits: readonly Edit[],
): string | undefined {
  const places: { from: number; to: number; now: string }[] = [];
  for (const { old, new: now } of edits) {
    if (old === null) continue;
    const from = text.indexOf(old);
    if (from < 0) return undefined;
    places.push({ from, to: from + old.length, now });
  }
  places.sort((a, b) => a.from - b.from);
  let made = "";
  let next = 0;
  for (const { from, to, now } of places) {
    made += text.slice(next, from) + now;
    next = to;
  }
  made += text.slice(next);
  // What is added begins on a line of its own.
  for (const { old, new: now } of edits) {
    if (old !== null) continue;
    if (made !== "" && !made.endsWith("\n")) made += "\n";
    made += now;
  }
  return made;
}
