// What waits in a project and is marked on no row below that of the project. The
// two together are everything that waits there, each of them once.

import type { InboxItem } from "@goober/protocol";
import { thingOf } from "../../workarea/layout/tree.ts";

/**
 * `sessions` are those with a row. `marked` is what has the amber mark in their
 * tabs, as `thingOf` writes it.
 */
export function withoutRow(
  items: readonly InboxItem[],
  project: string,
  sessions: ReadonlySet<string>,
  marked: ReadonlySet<string>,
): InboxItem[] {
  const hasRow = ({ kind, about, detail }: InboxItem): boolean => {
    // Its tab can be in any session, or on the screen for a new one.
    if (kind === "run_asks")
      return marked.has(thingOf({ kind: "coding_run", ref: about.run_id }));
    // Agents that are held, and what they ask, are marked in their conversation.
    const isInTalk = "spending" in detail || "decision" in detail;
    return isInTalk && sessions.has(about.session_id ?? "");
  };
  return items.filter((item) => item.project_id === project && !hasRow(item));
}
