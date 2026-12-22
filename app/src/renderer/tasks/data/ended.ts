// What a thread that is about to end says of the tasks that came up in it. The
// engine counts them, and where there are none nothing is said.

import type { MergeMode, TaskCounts } from "@goober/protocol";
import { ENDED } from "../words.ts";

/** It is let go: what is skipped, and what waits for another word. */
export const ofLetGo = ({ waiting, open, open_elsewhere }: TaskCounts) =>
  sentences(
    waiting > 0 && ENDED.skipped(waiting),
    open > 0 && ENDED.setAside(open),
    open_elsewhere > 0 && ENDED.elsewhere(open_elsewhere, open),
  );

/** It comes back, or goes on elsewhere: nothing becomes of them. */
export const ofMerge = ({ waiting, accepted }: TaskCounts, mode: MergeMode) =>
  sentences(
    accepted > 0 && ENDED.stay(accepted),
    waiting > 0 && ENDED.wait(waiting),
    mode === "handoff" && accepted + waiting > 0 && ENDED.startsEmpty,
  );

/** In one line. */
const sentences = (...all: (string | false)[]): string | undefined =>
  all.filter((each) => each !== false).join(" ") || undefined;
