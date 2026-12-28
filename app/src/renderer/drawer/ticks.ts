// Marking a changed file as viewed, in the list of them and in the tab of one.

import type { ChangedFile, ViewedMark } from "@goober/protocol";
import { useState } from "react";
import { explain } from "../nav/data/problems.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { type ChangesSeen, canBeViewed } from "./data/changes.ts";

export interface Ticks {
  markOf: (path: string) => ViewedMark | null | undefined;
  /**
   * Mark it, or take the mark away. Resolves to whether it is viewed now, or to
   * nothing when it is as before.
   */
  tick: (file: ChangedFile) => Promise<boolean | undefined>;
}

export function useTicks(
  marks: ChangesSeen["marks"],
  setViewed: (file: ChangedFile, viewed: boolean) => Promise<void>,
): Ticks {
  // What the user has just ticked, until the engine has it.
  const [ticked, setTicked] = useState<ReadonlyMap<string, boolean>>(new Map());
  return {
    markOf(path) {
      const now = ticked.get(path);
      if (now !== undefined) return now ? "viewed" : null;
      return marks === undefined ? "unknown" : marks.get(path);
    },
    async tick(file) {
      const { path } = file;
      if (ticked.has(path) || !canBeViewed(file)) return undefined;
      const isViewed = marks?.get(path) !== "viewed";
      setTicked((now) => new Map(now).set(path, isViewed));
      let isDone = true;
      try {
        await setViewed(file, isViewed);
        announce(isViewed ? "Viewed" : "Not viewed");
      } catch (error) {
        isDone = false;
        const still = isViewed ? "Not marked as viewed." : "Still marked.";
        toast({ text: `${still} ${explain(error)}` });
      }
      setTicked((now) => {
        const next = new Map(now);
        next.delete(path);
        return next;
      });
      return isDone ? isViewed : undefined;
    },
  };
}
