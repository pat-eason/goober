// The files that somebody most likely means who has written an `@` and nothing after
// it: those that are open in the tabs of this session, and then what has changed in
// the project's folder.

import type { ChangedFile, Place, Project } from "@goober/protocol";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { changedNow } from "../../drawer/data/changes.ts";
import { fileBy, pathOf } from "../../files/data/known.ts";
import type { AreaState } from "../../workarea/data/area.ts";
import { areaOf } from "../../workarea/data/areas.ts";
import { tabsOf } from "../../workarea/layout/tree.ts";
import { type FileNamed, fileNamed, MOST_FILES } from "./files-named.ts";

/**
 * One that is gone can't be looked at any more. One that usually has secrets in it is
 * named by whoever wants to name it, and isn't suggested.
 */
const isThere = ({ kind, hidden, secrets_hint }: ChangedFile): boolean =>
  !["deleted", "staged_only", "nested"].includes(kind) &&
  hidden === null &&
  !secrets_hint;

/** Paths in one folder. The first of them are the likeliest. */
export function nearest(
  folder: string,
  open: readonly string[],
  changed: readonly ChangedFile[],
): FileNamed[] {
  const paths = [...open, ...changed.filter(isThere).map(({ path }) => path)];
  return [...new Set(paths)]
    .flatMap((path) => fileNamed(folder, path) ?? [])
    .slice(0, MOST_FILES);
}

/** The files in the tabs, the one that was in front last first. */
export function openIn(
  { layout, used }: Pick<AreaState, "layout" | "used">,
  folder: string,
): string[] {
  const tabs = layout ? tabsOf(layout).filter((it) => it.kind === "file") : [];
  const at = (id: string) => {
    const place = used.indexOf(id);
    return place < 0 ? used.length : place;
  };
  return tabs
    .toSorted((a, b) => at(a.id) - at(b.id))
    .flatMap(({ ref }) => {
      const file = fileBy(ref);
      const path = file?.folder_id === folder ? pathOf(file) : undefined;
      return path ?? [];
    });
}

const NONE: readonly FileNamed[] = [];
const NOTHING: readonly ChangedFile[] = [];
const never = () => () => {};

/** `place` is undefined where there are no tabs. Git is asked while it `isAsked`. */
export function useFilesNear(
  project: Project | undefined,
  place: Place | undefined,
  isAsked: boolean,
): readonly FileNamed[] {
  const folder = project?.workspace.id;
  const area = place === undefined ? undefined : areaOf(place);
  const state = useSyncExternalStore(area?.watch ?? never, () => area?.state());
  const [changed, setChanged] = useState(NOTHING);
  useEffect(() => {
    if (!isAsked || folder === undefined) return;
    let wanted = true;
    changedNow(folder).then(
      (files) => wanted && setChanged(files),
      // A folder without git has none, and the tabs are still there.
      () => wanted && setChanged(NOTHING),
    );
    return () => {
      wanted = false;
    };
  }, [isAsked, folder]);
  return useMemo(() => {
    if (!isAsked || folder === undefined) return NONE;
    return nearest(folder, state ? openIn(state, folder) : [], changed);
  }, [isAsked, folder, state, changed]);
}
