// The views of terminals that pages have open, over one pair of connections.
//
// The engine knows a view by a number that its client chooses, and sends output
// under that number on the stream connection. Here is the only place that
// chooses one, and a page never learns it: what it has is a port, and a port
// leads to one view. The numbers go on from one pair of connections to the
// next, and each pair has a list of its own. So a frame that belonged to an old
// connection finds nobody.
//
// The page grants credit in bytes and the engine stops when it is used up. The
// back pressure runs from the page to the engine, and this only passes it on.
// It does not trust either side to keep to it: a page cannot grant so much that
// this process would have to hold it, and an engine that sends without credit
// is no longer read.

import type { Attached, ErrorBody, Method, Outcome } from "@goober/protocol";
import {
  appError,
  MAX_CREDIT,
  type TerminalEnd,
  type TerminalMessage,
} from "../../preload/api.ts";
import type { Connection } from "./connection.ts";
import { encodeCredit, type Frame, FrameError } from "./frames.ts";
import type { Outlet } from "./outlet.ts";

/**
 * How far the engine may go beyond the credit before it is no longer read. It
 * never should. This is for output that came before the answer which says how
 * much of it is the snapshot.
 */
export const MAX_OVERDRAFT = 2 * 1024 * 1024;

const NUMBER_LENGTH = 4;

interface View {
  outlet: Outlet;
  /** Credit granted minus live output passed on or held. */
  balance: number;
  /** What is still to come of the snapshot, which costs nothing. */
  snapshot: number;
  /**
   * Output that overtook the answer to the request, which travels on the other
   * connection. Undefined once that has come.
   */
  early: Uint8Array[] | undefined;
  /** Credit that was granted before the engine knew of the view. */
  promised: number;
}

export interface ViewsHost {
  stream: Connection;
  /** Ask on the control connection that the stream connection belongs to. */
  ask: (method: Method, params: object) => Promise<Outcome>;
  /** A number that was never used before. */
  nextNumber: () => number;
}

export class Views {
  readonly #host: ViewsHost;
  readonly #open = new Map<number, View>();
  readonly #overdrawn = new Set<number>();
  #over = false;

  constructor(host: ViewsHost) {
    this.#host = host;
  }

  /** Show `terminal` on `outlet`, until either goes. */
  async open(terminal: string, credit: number, outlet: Outlet): Promise<void> {
    if (!Number.isInteger(credit) || credit < 0 || credit > MAX_CREDIT) {
      endView(outlet, badCredit());
      return;
    }
    if (this.#over) {
      endView(outlet, { ended: "lost" });
      return;
    }
    const number = this.#host.nextNumber();
    const view: View = {
      outlet,
      balance: credit,
      snapshot: 0,
      early: [],
      promised: 0,
    };
    this.#open.set(number, view);
    outlet.onMessage((message) => this.#grant(number, view, message));
    outlet.onClose(() => this.#leave(number, view));

    const params = { id: terminal, view: number, credit };
    const outcome = await this.#host.ask("terminal.attach", params);
    if (this.#open.get(number) !== view) {
      // The page did not wait. Only now is there something to let go of.
      if ("result" in outcome) this.#detach(number);
    } else if ("error" in outcome) {
      this.#end(number, { ended: "refused", error: outcome.error });
    } else {
      this.#attached(number, view, outcome.result as Attached);
    }
  }

  output({ payload }: Frame): void {
    if (payload.length < NUMBER_LENGTH)
      throw new FrameError("output of nobody");
    const number = new DataView(payload.buffer).getUint32(0);
    const view = this.#open.get(number);
    // It was closed a moment ago, and the engine does not know yet.
    if (view === undefined) return;
    const bytes = payload.subarray(NUMBER_LENGTH);
    if (view.early === undefined) this.#pass(number, view, bytes);
    else {
      view.early.push(bytes);
      view.balance -= bytes.length;
    }
    this.#judge(number, view);
  }

  /** Either connection is gone, and every view with it. */
  end(): void {
    this.#over = true;
    for (const number of [...this.#open.keys()])
      this.#end(number, { ended: "lost" });
  }

  #attached(number: number, view: View, attached: Attached): void {
    const { early = [] } = view;
    view.early = undefined;
    view.snapshot = attached.snapshot_bytes;
    view.outlet.post({ attached } satisfies TerminalMessage);
    for (const bytes of early) {
      if (this.#open.get(number) !== view) return;
      view.balance += bytes.length;
      this.#pass(number, view, bytes);
    }
    if (view.promised > 0)
      this.#host.stream.send(encodeCredit(number, view.promised));
    this.#judge(number, view);
  }

  #pass(number: number, view: View, bytes: Uint8Array): void {
    if (bytes.length === 0) {
      this.#end(number, { ended: "finished" });
      return;
    }
    const free = Math.min(view.snapshot, bytes.length);
    view.snapshot -= free;
    view.balance -= bytes.length - free;
    view.outlet.post(bytes satisfies TerminalMessage);
  }

  #grant(number: number, view: View, credit: unknown): void {
    if (this.#open.get(number) !== view) return;
    if (
      typeof credit !== "number" ||
      !Number.isInteger(credit) ||
      credit < 1 ||
      credit > MAX_CREDIT ||
      view.balance + credit > MAX_CREDIT
    ) {
      const attached = view.early === undefined;
      this.#end(number, badCredit());
      if (attached) this.#detach(number);
      return;
    }
    view.balance += credit;
    // Credit for a view that the engine does not have yet does nothing.
    if (view.early !== undefined) view.promised += credit;
    else this.#host.stream.send(encodeCredit(number, credit));
    this.#judge(number, view);
  }

  /** Read on, or do not, depending on whether this view is too far behind. */
  #judge(number: number, view: View): void {
    if (view.balance >= -MAX_OVERDRAFT || this.#open.get(number) !== view) {
      if (this.#overdrawn.delete(number) && this.#overdrawn.size === 0)
        this.#host.stream.resume();
      return;
    }
    this.#overdrawn.add(number);
    this.#host.stream.pause();
  }

  /** The page has closed its port, or is gone. */
  #leave(number: number, view: View): void {
    if (this.#open.get(number) !== view) return;
    this.#forget(number, view);
    // Otherwise the program would wait for credit that nobody grants.
    if (view.early === undefined) this.#detach(number);
  }

  #end(number: number, end: TerminalEnd): void {
    const view = this.#open.get(number);
    if (view === undefined) return;
    this.#forget(number, view);
    endView(view.outlet, end);
  }

  #forget(number: number, view: View): void {
    this.#open.delete(number);
    this.#judge(number, view);
  }

  #detach(number: number): void {
    if (!this.#over) void this.#host.ask("terminal.detach", { view: number });
  }
}

const badCredit = (): TerminalEnd =>
  refusal(
    appError("bad_request", `credit is a whole number up to ${MAX_CREDIT}`),
  );

export const refusal = (error: ErrorBody): TerminalEnd => ({
  ended: "refused",
  error,
});

/** Say why there is nothing more to come, and close the port. */
export function endView(outlet: Outlet, end: TerminalEnd): void {
  outlet.post(end satisfies TerminalMessage);
  outlet.close();
}
