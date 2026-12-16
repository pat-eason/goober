// The ports of the terminals that pages show, over one stream connection.
//
// The page grants credit in bytes and the engine stops when it is used up. So
// the back pressure of a terminal runs from the page to the engine, and this
// only passes it on. It does not trust either side to keep to it: a page cannot
// grant so much that this process would have to hold it, and an engine that
// sends without credit is no longer read.

import type { TerminalEnd, TerminalMessage } from "../../preload/api.ts";
import type { Connection } from "./connection.ts";
import { encodeCredit, type Frame, FrameError } from "./frames.ts";
import type { Outlet } from "./outlet.ts";

/** Most credit a terminal can have at any time. */
export const MAX_CREDIT = 4 * 1024 * 1024;

/**
 * How far the engine may go beyond the credit. The picture it sends when a
 * terminal is attached, and the frame in which credit runs out, are not
 * something a page can have asked for to the byte.
 */
export const MAX_OVERDRAFT = 2 * 1024 * 1024;

const ID_LENGTH = 4;
const MAX_ID = 0xffff_ffff;

interface Terminal {
  outlet: Outlet;
  /** Credit granted minus bytes passed on. */
  balance: number;
}

export class Terminals {
  readonly #open = new Map<number, Terminal>();
  readonly #overdrawn = new Set<number>();
  #stream: Connection | undefined;

  /** Undefined ends every port: what follows belongs to another attachment. */
  use(stream: Connection | undefined): void {
    this.#stream = stream;
    for (const id of [...this.#open.keys()]) this.#end(id, "lost");
  }

  open(id: number, outlet: Outlet): void {
    if (!Number.isInteger(id) || id < 0 || id > MAX_ID || this.#open.has(id)) {
      refuse(outlet, "refused");
      return;
    }
    if (this.#stream === undefined) {
      refuse(outlet, "lost");
      return;
    }
    const terminal: Terminal = { outlet, balance: 0 };
    this.#open.set(id, terminal);
    outlet.onMessage((message) => this.#credit(id, terminal, message));
    outlet.onClose(() => this.#forget(id, terminal));
  }

  output({ payload }: Frame): void {
    if (payload.length < ID_LENGTH) throw new FrameError("output of nobody");
    const view = new DataView(payload.buffer);
    const id = view.getUint32(0);
    const terminal = this.#open.get(id);
    // Its port was closed a moment ago, and the engine does not know yet.
    if (terminal === undefined) return;
    const bytes = payload.subarray(ID_LENGTH);
    terminal.outlet.post(bytes satisfies TerminalMessage);
    terminal.balance -= bytes.length;
    if (terminal.balance < -MAX_OVERDRAFT) {
      this.#overdrawn.add(id);
      this.#stream?.pause();
    }
  }

  #credit(id: number, terminal: Terminal, message: unknown): void {
    if (this.#open.get(id) !== terminal) return;
    if (
      typeof message !== "number" ||
      !Number.isInteger(message) ||
      message < 1 ||
      terminal.balance + message > MAX_CREDIT
    ) {
      this.#end(id, "refused");
      return;
    }
    terminal.balance += message;
    this.#stream?.send(encodeCredit(id, message));
    if (terminal.balance >= -MAX_OVERDRAFT) this.#readAgain(id);
  }

  #end(id: number, end: TerminalEnd): void {
    const terminal = this.#open.get(id);
    if (terminal === undefined) return;
    this.#forget(id, terminal);
    refuse(terminal.outlet, end);
  }

  #forget(id: number, terminal: Terminal): void {
    if (this.#open.get(id) !== terminal) return;
    this.#open.delete(id);
    this.#readAgain(id);
  }

  #readAgain(id: number): void {
    if (this.#overdrawn.delete(id) && this.#overdrawn.size === 0)
      this.#stream?.resume();
  }
}

function refuse(outlet: Outlet, closed: TerminalEnd): void {
  outlet.post({ closed } satisfies TerminalMessage);
  outlet.close();
}
