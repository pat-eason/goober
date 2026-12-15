// This file was generated from the Rust crate goober-protocol. Do not edit it.
import type { ProtocolVersion } from "./handshake.js";

export const PROTOCOL_VERSION: ProtocolVersion = { major: 0, minor: 1 };

/** The byte after a frame's length. */
export const FRAME_TYPE = { control: 1, output: 2, credit: 3 } as const;

/** Bytes before a frame's payload. */
export const FRAME_HEADER_LENGTH = 5;

/** Largest payload of each frame type, in bytes. */
export const MAX_PAYLOAD = {
  control: 4194304,
  output: 262144,
  credit: 8,
} as const;
