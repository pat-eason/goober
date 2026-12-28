// The files that are named in a conversation or a plan. Whoever wrote that can want
// to mislead, so a name only becomes something to press once there is such a file in
// the project, and then it opens that file to look at, as a click in the drawer
// does. What may contain secrets asks first there.
//
// People and agents leave out the folders of a file that they have talked about.
// Then it is the one file whose path ends like that. With two of them nobody knows
// which one was meant, and the name stays text.

import type { TabKind } from "@goober/protocol";
import { foldersNow } from "../drawer/data/folders.ts";
import { openFile } from "../files/open.ts";
import { type FoundFile, findPrinted } from "../files/printed.ts";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { tabFor } from "../workarea/layout/tree.ts";
import type { Line } from "./data/conversation.ts";
import { endsLike } from "./data/files-named.ts";
import type { FindNamed } from "./text/text.tsx";

/** The best ones come first, and these have exactly this name. */
const SAME_NAME = 20;

/** Each look starts git, and a long answer names many. So one after the other. */
let last: Promise<unknown> = Promise.resolve();
function inTurn<T>(look: () => Promise<T>): Promise<T> {
  const mine = last.then(look);
  last = mine.catch(() => {});
  return mine;
}

async function findByEnd(
  project: string,
  folder: string,
  path: string,
): Promise<FoundFile | undefined> {
  // Git is asked again after ten seconds at the earliest.
  await call("search.add_files", { workspace_id: folder });
  const found = await call("search.query", {
    text: path,
    kinds: ["file"],
    scope: { project },
    limit: SAME_NAME,
  });
  const [one, other] = endsLike(found, folder, path);
  return one !== undefined && other === undefined
    ? { folder, path: one }
    : undefined;
}

const tabOf = ({ session, thread }: Line): Beside =>
  thread === undefined
    ? { kind: "session", ref: session }
    : { kind: "thread", ref: thread };

/** The tab that names them. */
type Beside = { kind: TabKind; ref: string };

/** Paths are from the top of the project's own folder on, as agents see them. */
export function filesIn(
  line: Line,
  project: string,
  from: Beside = tabOf(line),
): FindNamed {
  const { session } = line;
  const open = async (
    at: { folder: string; path: string },
    line: number | undefined,
  ) => {
    const area = areaOf({ session });
    const { layout } = area.state();
    const here = layout && tabFor(layout, from);
    // What it says about the file stays there to be read.
    const how = { keyboard: true, beside: here?.id, line };
    await openFile(area, { session, ...at }, "whole", how);
  };
  return ({ path, line }) =>
    inTurn(async () => {
      const top = (await foldersNow(project)).find(
        ({ kind, state }) => kind === "project" && state === "ready",
      );
      if (top === undefined || top.path === "purged") return undefined;
      const at =
        (await findPrinted(project, top.path.text, path)) ??
        (await findByEnd(project, top.id, path));
      if (at === undefined) return undefined;
      return {
        path: at.path,
        open: () =>
          void open(at, line).catch((error) => toast({ text: explain(error) })),
      };
    });
}
