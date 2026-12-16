// This file was generated from the Rust crate goober-protocol. Do not edit it.
import type { ProtocolVersion } from "./handshake.js";
import type { Color, Icon } from "./workspace.js";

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

/** The colours of channels and projects, in the order they are given out. */
export const COLORS: readonly Color[] = [
  "rose",
  "lilac",
  "periwinkle",
  "sky",
  "mint",
  "sage",
  "sand",
  "grey",
];

/** The icons of channels and projects, in the order they are given out. */
export const ICONS: readonly Icon[] = [
  "cart",
  "tag",
  "card",
  "leaf",
  "rocket",
  "bolt",
  "book",
  "layers",
  "box",
  "flask",
  "shield",
  "flag",
  "chart",
  "globe",
  "compass",
  "wrench",
  "bell",
  "camera",
];

/** The most a client may send. Lengths count code points, as `[...text].length` does. */
export const LIMITS = {
  name: 100,
  title: 200,
  purpose: 500,
  persona: 20000,
  about: 10000,
  model: 128,
  pathBytes: 1023,
  secretBytes: 4096,
  agents: 16,
  page: 500,
} as const;

/** The same for the chat. `microUsd` is the largest limit, `rate` the highest price. */
export const CHAT_LIMITS = {
  message: 100000,
  microUsd: 1000000000000,
  rate: 1000000000000,
  page: 200,
  threadDepth: 16,
} as const;

/** The same for repositories. `setup` is the length of the command. */
export const WORKSPACE_LIMITS = {
  setup: 10000,
  copyFiles: 50,
  copyFileBytes: 10485760,
  copyAllBytes: 52428800,
} as const;

/** The most that terminals take. Sizes of text are in bytes, as UTF-8. */
export const TERMINAL_LIMITS = {
  terminals: 400,
  views: 400,
  cols: 1000,
  rows: 500,
  args: 1000,
  argsBytes: 262144,
  variables: 100,
  variablesBytes: 131072,
  inputBytes: 1048576,
} as const;

/** What a search looks at and gives. `hits` is for each kind. */
export const SEARCH_LIMITS = {
  text: 256,
  terms: 8,
  hits: 50,
  usualHits: 10,
} as const;
