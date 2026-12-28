// What a click, a double click and Return do with a file in one of the lists. The
// keyboard stays in the list, for whoever looks at one file after the other.

import type { Drawer, FileView } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { fileBy, pathOf } from "../files/data/known.ts";
import { isInFront, openFile, pathInFront } from "../files/open.ts";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import type { PartProps } from "./parts.ts";

export interface Opening {
  /** Until the next one is looked at. */
  look: (path: string, line?: number) => void;
  /** In a tab of its own. */
  keep: (path: string, line?: number) => void;
  /** The first time to look at it, and the second time to keep it and go there. */
  enter: (path: string, line?: number) => void;
}

export function openingIn(
  { area, session, folder: { id: folder }, choose }: PartProps,
  view: FileView,
): Opening {
  const open = (
    path: string,
    how: { keep?: boolean; keyboard?: boolean; line: number | undefined },
  ) => {
    // Now it is the user who has chosen what the drawer shows.
    choose({});
    openFile(area, { session, folder, path }, view, how)
      .then((ref) => {
        if (ref !== undefined) return area.changeDrawer({ selection: ref });
      })
      .catch((error) => toast({ text: explain(error) }));
  };
  return {
    look: (path, line) => open(path, { line }),
    keep: (path, line) => open(path, { keep: true, line }),
    enter(path, line) {
      const again = isInFront(area, { folder, path }, view);
      open(path, { keep: again, keyboard: again, line });
    },
  };
}

/** The path of the file in front, so that its row can say that it is there. */
export function useInFront({ area, folder: { id } }: PartProps) {
  const read = () => pathInFront(area, id);
  return useSyncExternalStore(area.watch, read, read);
}

/** The path of the file that was opened last from the drawer of this session. */
export const selectedIn = (
  { selection }: Drawer,
  folder: string,
): string | undefined => {
  const file = fileBy(selection);
  return file?.folder_id === folder ? pathOf(file) : undefined;
};
