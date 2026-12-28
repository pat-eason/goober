// Which channels and projects are folded in the sidebar. The engine keeps their
// ids, so that they still are when the app opens again.

import { useMemo } from "react";
import { changeFolded, readAll, useSetting } from "./workspace.ts";

/** As many as the engine takes. */
const MOST = 2_000;
const NONE: readonly string[] = [];

export function useFolded(): ReadonlySet<string> {
  const ids = useSetting("ui.folded") ?? NONE;
  return useMemo(() => new Set(ids), [ids]);
}

/** Without what is no longer there. Of too many, those from the longest ago go. */
export function withFold(
  now: readonly string[],
  ids: readonly string[],
  isFolded: boolean,
  isThere: (id: string) => boolean,
): string[] {
  const others = now.filter((id) => !ids.includes(id) && isThere(id));
  return (isFolded ? [...others, ...ids] : others).slice(-MOST);
}

const isThere = (id: string): boolean =>
  readAll("projects").has(id) || readAll("channels").has(id);

/** When it can't be kept, the page shows it as it was before. */
export function fold(ids: readonly string[], isFolded: boolean): void {
  changeFolded((now) => withFold(now, ids, isFolded, isThere)).catch(() => {});
}
