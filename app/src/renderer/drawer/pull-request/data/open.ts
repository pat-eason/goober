// The pull requests that are on display, one for each folder, whatever shows them:
// the button in the top bar, the drawer, or both. In every session of a project it
// is the same one.

import { useLayoutEffect, useMemo, useSyncExternalStore } from "react";
import { isFollowing, listen } from "../../../nav/data/workspace.ts";
import { call } from "../../../shell/engine.ts";
import { type Known, PullRequestStatus } from "./status.ts";

const all = new Map<string, PullRequestStatus>();

const isVisible = (): boolean => document.visibilityState === "visible";

function find(folder_id: string): PullRequestStatus {
  const there = all.get(folder_id);
  if (there) return there;
  const engine = {
    status: () => call("pr.status", { folder_id }),
    watch: (checks_shown: boolean) =>
      call("pr.watch", { folder_id, checks_shown }),
    unwatch: () => call("pr.unwatch", { folder_id }),
    refresh: () => call("pr.refresh", { folder_id }),
  };
  const now = { isFollowing: isFollowing(), isVisible: isVisible() };
  const status = new PullRequestStatus(folder_id, engine, now);
  all.set(folder_id, status);
  return status;
}

listen((message) => {
  for (const each of all.values()) each.receive(message);
});
document.addEventListener("visibilitychange", () => {
  for (const each of all.values()) each.setVisible(isVisible());
});

/** How fresh an answer is, is only worked out when somebody asks. */
const askAgain = () => {
  for (const each of all.values()) each.askAgain();
};
window.addEventListener("focus", askAgain);
window.goober.onSleep((isAsleep) => {
  for (const each of all.values()) each.setAsleep(isAsleep);
});

/** `checks` says that the list of them is on display, and not only the state. */
export function usePullRequest(
  folder: string,
  checks: boolean,
): [Known, PullRequestStatus] {
  const status = useMemo(() => find(folder), [folder]);
  useLayoutEffect(() => status.show(checks), [status, checks]);
  const known = useSyncExternalStore(status.listen, status.known, status.known);
  return [known, status];
}
