// The lists of tasks at the end of messages. The engine reads them, and says for
// each message what became of its list. Nothing here decides that something is a
// suggestion: a text that only looks like one stays a text.

import type { Message, Page, TaskBlock } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";

const TOGETHER_MS = 30;

/** By the message that each one is in. */
export type Blocks = ReadonlyMap<string, TaskBlock>;

const canChange = (message: Delivery): boolean =>
  message.push === "event" &&
  ["tasks.collected", "message.purged", "session.purged"].includes(
    message.kind,
  );

async function read(session: string): Promise<Blocks> {
  const blocks = new Map<string, TaskBlock>();
  let after: number | null = null;
  do {
    const page: Page<TaskBlock> = await call("tasks.blocks", {
      session_id: session,
      ...(after === null ? {} : { after }),
    });
    for (const block of page.items) blocks.set(block.message_id, block);
    after = page.next;
  } while (after !== null);
  return blocks;
}

const known = new Map<string, Asked<Blocks>>();

function blocksOf(session: string): Asked<Blocks> {
  let blocks = known.get(session);
  if (blocks === undefined) {
    blocks = new Asked(() => read(session), canChange, TOGETHER_MS);
    known.set(session, blocks);
  }
  return blocks;
}

/** What came of the list in this message. Undefined when it has none. */
export function useBlock({ id, session_id }: Message): TaskBlock | undefined {
  const { watch, now } = blocksOf(session_id);
  return useSyncExternalStore(watch, () => now()?.get(id));
}

// In the text --------------------------------------------------------------------

/** Alone on its line, above the list. */
const HEADER = "TASKS:";
const ITEM = "- ";

export interface Parted {
  /** What the message says before the list. */
  before: string;
  /** The list as the agent wrote it, without the line above it. */
  list: string;
}

/**
 * Take the list from the end of a text, so that it can be shown in another way.
 * Undefined when there is any doubt where it begins, or when something would be
 * left out by that. The engine is stricter: whoever asks has its word for it that
 * there is a list, or the text is still being written.
 */
export function part(text: string): Parted | undefined {
  const lines = text.split("\n");
  const at = lines.indexOf(HEADER);
  if (at === -1 || lines.lastIndexOf(HEADER) !== at) return undefined;
  const list = lines.slice(at + 1).filter((line) => line.trim() !== "");
  // The last line can be one that has only begun.
  const isList = list.every(
    (line, at) =>
      line.startsWith(ITEM) ||
      (at === list.length - 1 && ITEM.startsWith(line)),
  );
  if (!isList) return undefined;
  return { before: lines.slice(0, at).join("\n"), list: list.join("\n") };
}
