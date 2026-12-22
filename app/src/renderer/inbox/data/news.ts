// What is good to know and needs no answer. Nothing counts it and nothing marks
// it as read, so it is only asked for while Home shows it.

import type { InboxNews } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";
import { watchInbox } from "./inbox.ts";

const NONE: readonly InboxNews[] = [];
const TOGETHER_MS = 100;

const asked = new Asked<readonly InboxNews[]>(
  async () => (await call("inbox.news", {})).value.news,
  // It is made from the same things as the list of what waits. That is asked for
  // again after all of them, and this after that.
  () => false,
  TOGETHER_MS,
);

function watch(changed: () => void): () => void {
  const leave = asked.watch(changed);
  const leaveInbox = watchInbox(() => asked.soon());
  return () => {
    leaveInbox();
    leave();
  };
}

/** The newest first. Empty until it is known. */
export const useNews = (): readonly InboxNews[] =>
  useSyncExternalStore(watch, asked.now, asked.now) ?? NONE;
