// The versions of a document as the user thinks of them. While somebody writes, a
// version is made with each pause, and those together are one change.

import type { PlanDocumentVersion } from "@goober/protocol";

/** Versions that were written in one go. */
export interface Run {
  /** The newest of them, which has what became of it. */
  last: PlanDocumentVersion;
  /** The number of the oldest. */
  from: number;
  /** Each of them, the newest first. */
  all: readonly PlanDocumentVersion[];
}

/** One by itself. */
export const alone = (last: PlanDocumentVersion): Run => ({
  last,
  from: last.version,
  all: [last],
});

/** With a longer pause it is another change. */
const PAUSE_MS = 15 * 60_000;

const isTyped = ({
  written_by,
  restored_from,
  taken,
}: PlanDocumentVersion): boolean =>
  written_by.kind === "user" && restored_from === null && !taken;

/** Both with the newest first. */
export function runsOf(versions: readonly PlanDocumentVersion[]): Run[] {
  const runs: Run[] = [];
  let after: PlanDocumentVersion | undefined;
  for (const version of versions) {
    const run = runs.at(-1);
    const belongs =
      after !== undefined &&
      isTyped(after) &&
      isTyped(version) &&
      after.created_at - version.created_at <= PAUSE_MS;
    if (run && belongs) {
      run.from = version.version;
      run.all = [...run.all, version];
    } else runs.push(alone(version));
    after = version;
  }
  return runs;
}
