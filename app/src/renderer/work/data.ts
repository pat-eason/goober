// How the work in every project is doing: what has changed in its folder and what is
// known about its pull request, as the engine says it in one answer. What runs and
// what waits comes from where the sidebar and the tabs have it.

import type { WorkItem } from "@goober/protocol";
import { useEffect, useSyncExternalStore } from "react";
import type { Delivery } from "../../preload/api.ts";
import { Asked } from "../nav/data/asked.ts";
import { call } from "../shell/engine.ts";

/** The engine looks at a folder again after so long, and not before. */
const AGAIN_MS = 30_000;
const TOGETHER_MS = 200;
const ABOUT = ["project", "channel", "session", "message", "coding_run"];

export interface Overview {
  /** When this was so. */
  at: number;
  items: readonly WorkItem[];
}

const isVisible = (): boolean => document.visibilityState === "visible";

const canChange = (message: Delivery): boolean =>
  message.push === "live"
    ? message.kind === "work.changed"
    : message.push === "event" && ABOUT.includes(message.entity_type);

const overview = new Asked<Overview>(
  async () => {
    // Git has nothing to do for a window that nobody sees.
    const { items } = await call(
      "work.overview",
      isVisible() ? {} : { look_at: [] },
    );
    return { at: Date.now(), items };
  },
  canChange,
  TOGETHER_MS,
);

const lookAgain = () => {
  if (isVisible()) overview.soon();
};

/** Undefined until it is known. It is looked at again while somebody sees it. */
export function useOverview(): Overview | undefined {
  useEffect(() => {
    lookAgain();
    const timer = setInterval(lookAgain, AGAIN_MS);
    window.addEventListener("focus", lookAgain);
    document.addEventListener("visibilitychange", lookAgain);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", lookAgain);
      document.removeEventListener("visibilitychange", lookAgain);
    };
  }, []);
  return useSyncExternalStore(overview.watch, overview.now);
}
