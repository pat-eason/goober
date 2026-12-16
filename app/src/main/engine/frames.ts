// Frames as docs/PROTOCOL.md describes them: a length, a type, a payload.

import { FRAME_HEADER_LENGTH, FRAME_TYPE, MAX_PAYLOAD } from "@goober/protocol";

export type FrameKind = keyof typeof FRAME_TYPE;

export interface Frame {
  kind: FrameKind;
  /** Memory of its own. Sending a view of a larger buffer would send it all. */
  payload: Uint8Array<ArrayBuffer>;
}

const KINDS = new Map<number, FrameKind>(
  Object.entries(FRAME_TYPE).map(([kind, byte]) => [byte, kind as FrameKind]),
);

/** A stream that cannot be read on. There is no finding the next frame. */
export class FrameError extends Error {}

export function encodeFrame(kind: FrameKind, payload: Uint8Array): Buffer {
  if (payload.length > MAX_PAYLOAD[kind])
    throw new FrameError(`a ${kind} frame of ${payload.length} bytes`);
  const frame = Buffer.alloc(FRAME_HEADER_LENGTH + payload.length);
  frame.writeUInt32BE(payload.length, 0);
  frame[4] = FRAME_TYPE[kind];
  frame.set(payload, FRAME_HEADER_LENGTH);
  return frame;
}

export const encodeJson = (message: unknown): Buffer =>
  encodeFrame("control", Buffer.from(JSON.stringify(message)));

export function encodeCredit(terminal: number, bytes: number): Buffer {
  const payload = Buffer.alloc(MAX_PAYLOAD.credit);
  payload.writeUInt32BE(terminal, 0);
  payload.writeUInt32BE(bytes, 4);
  return encodeFrame("credit", payload);
}

export function decodeJson(payload: Uint8Array): object {
  let message: unknown;
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(payload);
    message = JSON.parse(text);
  } catch {
    // The parser's own message quotes what it read. This one says nothing.
  }
  if (typeof message !== "object" || message === null)
    throw new FrameError("a control frame that holds no message");
  return message;
}

/**
 * Splits received bytes into frames. Holds at most one unfinished frame and
 * what came with it, and no memory for a length that was only announced.
 */
export class FrameDecoder {
  #received: Uint8Array[] = [];
  #size = 0;
  #next: { kind: FrameKind; length: number } | undefined;
  readonly #accepts: FrameKind;

  /** Each connection carries one type of frame towards the client. */
  constructor(accepts: FrameKind) {
    this.#accepts = accepts;
  }

  feed(chunk: Uint8Array): void {
    if (chunk.length === 0) return;
    this.#received.push(chunk);
    this.#size += chunk.length;
  }

  /** The next whole frame, or undefined until more has arrived. */
  next(): Frame | undefined {
    if (this.#next === undefined) {
      if (this.#size < FRAME_HEADER_LENGTH) return undefined;
      const head = this.#take(FRAME_HEADER_LENGTH);
      const length = new DataView(head.buffer).getUint32(0);
      const kind = KINDS.get(head[4] as number);
      if (kind !== this.#accepts) throw new FrameError("an unexpected frame");
      if (length > MAX_PAYLOAD[kind])
        throw new FrameError(`a ${kind} frame of ${length} bytes`);
      this.#next = { kind, length };
    }
    const { kind, length } = this.#next;
    if (this.#size < length) return undefined;
    this.#next = undefined;
    return { kind, payload: this.#take(length) };
  }

  /** What came after the last frame, for a decoder that takes over from here. */
  rest(): Uint8Array {
    return this.#take(this.#size);
  }

  #take(length: number): Uint8Array<ArrayBuffer> {
    const taken = new Uint8Array(length);
    let filled = 0;
    let used = 0;
    while (filled < length) {
      const chunk = this.#received[used] as Uint8Array;
      const part = chunk.subarray(0, length - filled);
      taken.set(part, filled);
      filled += part.length;
      if (part.length < chunk.length)
        this.#received[used] = chunk.subarray(part.length);
      else used++;
    }
    this.#received.splice(0, used);
    this.#size -= length;
    return taken;
  }
}
