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

/** The same for the chat. `microUsd` and `planRequests` are the largest limits, `rate` the highest price. */
export const CHAT_LIMITS = {
  message: 100000,
  microUsd: 1000000000000,
  planRequests: 100000,
  rate: 1000000000000,
  page: 200,
  clientId: 64,
  threadDepth: 16,
} as const;

/** What signs the user's Claude program in, for `terminal.spawn`. Nothing reads what it prints. */
export const CLAUDE_SIGN_IN: readonly string[] = ["claude", "auth", "login"];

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
  title: 200,
} as const;

/** What a search looks at and gives. `hits` is for each kind. */
export const SEARCH_LIMITS = {
  text: 256,
  terms: 8,
  hits: 50,
  usualHits: 10,
} as const;

/** The most that is shown of a file or a folder, and the workspaces that can be watched at once. */
export const FILE_LIMITS = {
  bytes: 2097152,
  lines: 50000,
  longLine: 5000,
  entries: 5000,
  watches: 2,
  found: 300,
} as const;

/** The longest file of a skill, the longest text that it can become with what the user wrote, and how many files one list looks into. */
export const SKILL_LIMITS = {
  bytes: 65536,
  filled: 262144,
  listed: 300,
} as const;

/** The same for what has changed. `lines` and `bytes` are what a diff has before somebody has to ask twice. */
export const CHANGE_LIMITS = {
  files: 5000,
  lines: 5000,
  bytes: 204800,
  mostBytes: 2097152,
  fileBytes: 16777216,
} as const;

/** The same for tasks. `live` is how many there can be to do, `waiting` how many suggestions. */
export const TASK_LIMITS = {
  title: 200,
  details: 2000,
  doneWhen: 1000,
  live: 60,
  waiting: 30,
} as const;

/** The same for decisions. `answers` is how many a question can have at most. */
export const DECISION_LIMITS = {
  question: 200,
  answer: 200,
  answers: 4,
} as const;

/** The same for the tabs of a session. `programs` are terminals and coding runs together. `ratio` and `drawer` are from the least to the most. */
export const LAYOUT_LIMITS = {
  depth: 6,
  tabs: 48,
  programs: 16,
  pathBytes: 1024,
  ratio: [0.05, 0.95],
  drawer: [280, 640],
} as const;

/** What the decision inbox gives at once. `laterDays` is how far ahead something can be put off. */
export const INBOX_LIMITS = {
  items: 500,
  laterDays: 7,
  quotes: 2,
  quote: 280,
  tasks: 3,
  decision: 1500,
  news: 50,
} as const;

/** The most that a plan document has, and a project of them. `byOthers` is how many of those anybody but the user can make. `edits` are for one call. */
export const PLAN_DOCUMENT_LIMITS = {
  bytes: 65536,
  lines: 4000,
  title: 120,
  documents: 20,
  byOthers: 10,
  edits: 20,
  editsBytes: 24576,
} as const;

/** The same for the comments on a file. `lines` is how many one of them is about, `comments` how many of a folder are not done. */
export const REVIEW_LIMITS = {
  body: 10000,
  lines: 200,
  comments: 500,
} as const;

/** The most that is kept of what the user is still writing. `text` and `all` are bytes, as they stand in an answer. */
export const UNSENT_LIMITS = {
  name: 200,
  text: 1048576,
  all: 3145728,
} as const;

/** From the first character to the second, with both, as code points. */
export type CharacterRange = readonly [first: number, last: number];

/**
 * Characters that show nothing where they stand, or reorder the text around them. Show each
 * as `<U+202E>`. Control characters are not in it. Those of the next two lists are.
 */
export const HIDDEN_CHARACTERS: readonly CharacterRange[] = [
  [0x00ad, 0x00ad],
  [0x034f, 0x034f],
  [0x061c, 0x061c],
  [0x115f, 0x1160],
  [0x17b4, 0x17b5],
  [0x180b, 0x180f],
  [0x200b, 0x200f],
  [0x2028, 0x202e],
  [0x2060, 0x206f],
  [0x2800, 0x2800],
  [0x3164, 0x3164],
  [0xfe00, 0xfe0f],
  [0xfeff, 0xfeff],
  [0xffa0, 0xffa0],
  [0xfff0, 0xfffb],
  [0x13430, 0x1343f],
  [0x1bca0, 0x1bca3],
  [0x1d173, 0x1d17a],
  [0xe0000, 0xe0fff],
];

/** Fine between two visible characters outside of ASCII, one at a time. Otherwise they hide. */
export const JOINERS: readonly CharacterRange[] = [[0x200c, 0x200d]];

/** Fine right after a visible character, one at a time. Otherwise they hide. */
export const VARIATION_SELECTORS: readonly CharacterRange[] = [
  [0xfe00, 0xfe0f],
  [0xe0100, 0xe01ef],
];
