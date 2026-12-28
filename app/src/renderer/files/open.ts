// Opening a file in a tab. Only for what the user does with it: a click on its
// row in the drawer, or Return.

import type { FileView } from "@goober/protocol";
import { call } from "../shell/engine.ts";
import type { Area } from "../workarea/data/area.ts";
import {
  frontOf,
  stackOf,
  stackWith,
  tabFor,
  tabsOf,
} from "../workarea/layout/tree.ts";
import { openTab } from "../workarea/open-tab.ts";
import { fileBy, learn, pathOf } from "./data/known.ts";
import type { LineAt } from "./data/picked.ts";
import { wantLine } from "./data/wanted.ts";

export interface FileAt {
  session: string;
  /** One of `workspace.folders`. */
  folder: string;
  /** From the top of that folder on, as the engine has said it. */
  path: string;
}

interface Opening {
  keep?: boolean;
  keyboard?: boolean;
  /** The id of a tab. */
  beside?: string | undefined;
  line?: number | LineAt | undefined;
}

/** Counts what the user wanted to open. The last one is what they want to see. */
let wishes = 0;

/**
 * Show it, by itself or by what has changed in it. It takes the place of the
 * last one that was only looked at, unless the user wants to `keep` it. Without
 * one it opens in the pane in use, or `beside` a tab. The keyboard stays where it
 * is without `keyboard`. With a `line` it goes to that one. Resolves to the id of
 * the file, or to nothing when the user has gone on to another one meanwhile.
 */
export async function openFile(
  area: Area,
  { session, folder, path }: FileAt,
  view: FileView,
  { keep = false, keyboard = false, beside, line }: Opening = {},
): Promise<string | undefined> {
  const wish = ++wishes;
  const file = await call("work_layout.file_ref", {
    session_id: session,
    folder_id: folder,
    path,
  });
  if (wish !== wishes) return undefined;
  learn([file]);
  const { ref, folder_id } = file;
  // Before it is on display: the next key can already be for that line.
  if (line !== undefined) wantLine(ref, line, view);
  await area.together(() => {
    const flags = { folder: folder_id, preview: !keep, view };
    const where = beside === undefined ? "pane_in_use" : { beside };
    const stored = openTab("file", ref, where, {
      area,
      keyboard,
      flags,
    });
    const { layout, isNarrow } = area.state();
    const tab = layout && tabFor(layout, { kind: "file", ref });
    if (keyboard || isNarrow || tab === undefined) return stored;
    // It is where the user is now, also while the keyboard is somewhere else.
    return Promise.all([stored, area.goTo(tab.id, false)]);
  });
  return ref;
}

/** The path of the file of this folder that the user has in front now. */
export function pathInFront(area: Area, folder: string): string | undefined {
  const { layout, inUse } = area.state();
  const tab = frontOf(layout && stackOf(layout, inUse));
  const file = tab?.kind === "file" ? fileBy(tab.ref) : undefined;
  return file?.folder_id === folder ? pathOf(file) : undefined;
}

/** Whether it is in front in its pane, and shown in this way. */
export function isInFront(
  area: Area,
  { folder, path }: Omit<FileAt, "session">,
  view: FileView,
): boolean {
  const { layout } = area.state();
  if (layout === undefined) return false;
  const tab = tabsOf(layout).find(({ kind, ref }) => {
    const file = kind === "file" ? fileBy(ref) : undefined;
    return file?.folder_id === folder && pathOf(file) === path;
  });
  return (
    tab?.flags?.view === view && stackWith(layout, tab.id)?.active === tab.id
  );
}
