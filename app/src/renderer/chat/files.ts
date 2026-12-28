// The files that are named in a conversation. Whoever wrote that can want to
// mislead, so a name only becomes something to press once there is such a file in
// the project, and then it opens that file to look at, as a click in the drawer
// does. What may contain secrets asks first there.

import { foldersNow } from "../drawer/data/folders.ts";
import { wantLine } from "../files/data/wanted.ts";
import { openFile } from "../files/open.ts";
import { findPrinted } from "../files/printed.ts";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import type { FindFile } from "../terminal/emulator/view.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { tabFor } from "../workarea/layout/tree.ts";
import type { Line } from "./data/conversation.ts";

/** Each look starts git, and a long answer names many. So one after the other. */
let last: Promise<unknown> = Promise.resolve();
function inTurn<T>(look: () => Promise<T>): Promise<T> {
  const mine = last.then(look);
  last = mine.catch(() => {});
  return mine;
}

/** Paths are from the top of the project's own folder on, as agents see them. */
export function filesIn({ session, thread }: Line, project: string): FindFile {
  const open = async (
    at: { folder: string; path: string },
    line: number | undefined,
  ) => {
    const area = areaOf({ session });
    const { layout } = area.state();
    const here =
      layout &&
      tabFor(
        layout,
        thread === undefined
          ? { kind: "session", ref: session }
          : { kind: "thread", ref: thread },
      );
    // What it says about the file stays there to be read.
    const how = { keyboard: true, beside: here?.id };
    const ref = await openFile(area, { session, ...at }, "whole", how);
    if (ref !== undefined && line !== undefined) wantLine(ref, line);
  };
  return ({ path, line }) =>
    inTurn(async () => {
      const top = (await foldersNow(project)).find(
        ({ kind, state }) => kind === "project" && state === "ready",
      )?.path;
      if (top === undefined || top === "purged") return undefined;
      const at = await findPrinted(project, top.text, path);
      if (at === undefined) return undefined;
      return () =>
        void open(at, line).catch((error) => toast({ text: explain(error) }));
    });
}
