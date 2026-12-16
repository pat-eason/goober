// What comes out of one port, on its way into the emulator.
//
// The engine sends no more than it has credit for, and gets new credit only for
// what the emulator has finished with. So however fast a program prints, at
// most `CREDIT` bytes are waiting in this page. The program waits instead.

import type { TerminalEnd, TerminalMessage } from "../../../preload/api.ts";
import { ColorGuard } from "./color-guard.ts";

/** Bytes that may be on their way or waiting. */
export const CREDIT = 512 * 1024;
/** Credit goes back in pieces of at least this size, and not for each byte. */
export const CREDIT_STEP = 64 * 1024;

/** What xterm.js does here, and nothing else of it. */
export interface Emulator {
  resize(cols: number, rows: number): void;
  /** `parsed` runs when it has finished with these bytes, and not before. */
  write(bytes: Uint8Array, parsed: () => void): void;
}

export interface FeedEvents {
  /** The screen as it was is there. What comes now is new. */
  restored(): void;
  /** Output came. */
  moved(): void;
  /** Nothing more will come, and everything before it was dealt with. */
  ended(end: TerminalEnd): void;
}

export class Feed {
  /** Live output so far, and how much of that the emulator is done with. */
  received = 0;
  parsed = 0;
  /** The most that was waiting at any time. */
  mostWaiting = 0;
  readonly guard: ColorGuard | undefined;
  /** Time spent in the guard, for the benchmark. */
  guardMs = 0;

  readonly #port: MessagePort;
  readonly #emulator: Emulator;
  readonly #events: FeedEvents;
  #snapshotLeft = 0;
  #writing = 0;
  #owed = 0;
  #end: TerminalEnd | undefined;
  #closed = false;

  constructor(
    port: MessagePort,
    emulator: Emulator,
    events: FeedEvents,
    guarded = true,
  ) {
    this.#port = port;
    this.#emulator = emulator;
    this.#events = events;
    this.guard = guarded ? new ColorGuard() : undefined;
    port.onmessage = ({ data }) => this.#receive(data as TerminalMessage);
  }

  /** Stop looking. The engine lets the program go on. */
  close(): void {
    this.#closed = true;
    this.#port.close();
  }

  #receive(message: TerminalMessage): void {
    if (this.#closed) return;
    if (message instanceof Uint8Array) this.#output(message);
    else if ("attached" in message) {
      const { cols, rows, snapshot_bytes } = message.attached;
      this.#snapshotLeft = snapshot_bytes;
      this.#emulator.resize(cols, rows);
      if (snapshot_bytes === 0) this.#events.restored();
    } else {
      this.#end = message;
      const held = this.guard?.flush();
      if (held?.length) this.#write(held, () => {});
      this.#endWhenDone();
    }
  }

  #output(bytes: Uint8Array): void {
    const free = Math.min(this.#snapshotLeft, bytes.length);
    if (free > 0) {
      this.#snapshotLeft -= free;
      const isAll = this.#snapshotLeft === 0;
      // Not guarded: however long it is, only its last screen gets drawn.
      this.#write(bytes.subarray(0, free), () => {
        if (isAll) this.#events.restored();
      });
    }
    const size = bytes.length - free;
    if (size === 0) return;
    this.received += size;
    this.mostWaiting = Math.max(this.mostWaiting, this.received - this.parsed);
    this.#events.moved();
    const live = bytes.subarray(free);
    const start = performance.now();
    const guarded = this.guard?.filter(live, start) ?? live;
    this.guardMs += performance.now() - start;
    this.#write(guarded, () => {
      this.parsed += size;
      this.#owe(size);
    });
  }

  #write(bytes: Uint8Array, parsed: () => void): void {
    this.#writing += 1;
    this.#emulator.write(bytes, () => {
      this.#writing -= 1;
      if (this.#closed) return;
      parsed();
      this.#endWhenDone();
    });
  }

  #owe(bytes: number): void {
    this.#owed += bytes;
    if (this.#owed < CREDIT_STEP || this.#end !== undefined) return;
    this.#port.postMessage(this.#owed);
    this.#owed = 0;
  }

  #endWhenDone(): void {
    if (this.#end === undefined || this.#writing > 0) return;
    const end = this.#end;
    this.close();
    this.#events.ended(end);
  }
}
