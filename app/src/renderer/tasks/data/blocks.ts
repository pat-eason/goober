// The lists of tasks at the end of messages. The engine reads them, and says for
// each message what became of its list. Nothing here decides that something is a
// suggestion: a text that only looks like one stays a text.

import type { DecisionBlock, Message, Page, TaskBlock } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { Asked } from "../../nav/data/asked.ts";
import { call } from "../../shell/engine.ts";

const TOGETHER_MS = 30;

interface At {
  session_id: string;
  after?: number;
}

/** What the engine says about the messages of a session, by the message. */
class Blocks<T extends { message_id: string }> {
  readonly #known = new Map<string, Asked<ReadonlyMap<string, T>>>();
  readonly #page: (at: At) => Promise<Page<T>>;
  readonly #canChange: (message: Delivery) => boolean;

  constructor(page: (at: At) => Promise<Page<T>>, collected: string) {
    const kinds = [collected, "message.purged", "session.purged"];
    this.#page = page;
    this.#canChange = (message) =>
      message.push === "event" && kinds.includes(message.kind);
  }

  of(session: string): Asked<ReadonlyMap<string, T>> {
    let blocks = this.#known.get(session);
    if (blocks === undefined) {
      const read = () => this.#read(session);
      blocks = new Asked(read, this.#canChange, TOGETHER_MS);
      this.#known.set(session, blocks);
    }
    return blocks;
  }

  async #read(session_id: string): Promise<ReadonlyMap<string, T>> {
    const blocks = new Map<string, T>();
    let after: number | null = null;
    do {
      const page: Page<T> = await this.#page({
        session_id,
        ...(after === null ? {} : { after }),
      });
      for (const block of page.items) blocks.set(block.message_id, block);
      after = page.next;
    } while (after !== null);
    return blocks;
  }
}

const tasks = new Blocks<TaskBlock>(
  (at) => call("tasks.blocks", at),
  "tasks.collected",
);
const decisions = new Blocks<DecisionBlock>(
  (at) => call("decisions.blocks", at),
  "decisions.collected",
);

/** What came of the list in this message. Undefined when it has none. */
export function useBlock({ id, session_id }: Message): TaskBlock | undefined {
  const { watch, now } = tasks.of(session_id);
  return useSyncExternalStore(watch, () => now()?.get(id));
}

/** What came of the question in this message. Undefined when it asks nothing. */
export function useDecisionBlock({
  id,
  session_id,
}: Pick<Message, "id" | "session_id">): DecisionBlock | undefined {
  const { watch, now } = decisions.of(session_id);
  return useSyncExternalStore(watch, () => now()?.get(id));
}

/**
 * Why no list was taken from a message that has one: it asks the user to decide
 * something as well, and the engine reads neither then. In the engine's words.
 */
export function useNotTaken(message: Message): string | undefined {
  const block = useDecisionBlock(message);
  return block?.outcome === "two_kinds" ? block.says : undefined;
}

// In the text --------------------------------------------------------------------

/** Alone on its line, above the list. */
const HEADER = "TASKS:";
const ITEM = "- ";
/** A question to the user, also in a quote. No list is taken beside it. */
const ASKS = /^(?:\s*>[\s>]*)?DECISION:/m;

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
  if (ASKS.test(text)) return undefined;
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
