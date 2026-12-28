// What a click with the Command key on a path in a terminal does: it opens the
// file beside that terminal, in the same session, at the line that was named.

import { openFile } from "../../files/open.ts";
import { findPrinted } from "../../files/printed.ts";
import { explain } from "../../nav/data/problems.ts";
import { toast } from "../../settings/parts/messages.ts";
import * as terminals from "../../terminal/data.ts";
import type { FindFile } from "../../terminal/emulator/view.ts";
import { areaOf } from "../data/areas.ts";
import type { PanelProps } from "./kinds.ts";

/** Undefined where no file can be opened: outside of a session and its project. */
export function filesFor(
  { place, project }: Pick<PanelProps, "place" | "project">,
  terminal: string,
): FindFile | undefined {
  if (project === undefined || place === "home" || !("session" in place))
    return undefined;
  const { session } = place;
  return async ({ path, line }) => {
    const cwd = terminals.all().get(terminal)?.cwd;
    if (cwd === undefined || cwd === "purged") return undefined;
    const at = await findPrinted(project, cwd.text, path);
    if (at === undefined) return undefined;
    const where = { session, ...at };
    const how = { keyboard: true, line };
    return () =>
      void openFile(areaOf(place), where, "whole", how).catch((error) =>
        toast({ text: explain(error) }),
      );
  };
}
