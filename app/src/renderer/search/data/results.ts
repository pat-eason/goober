// What the list shows, and in which order. The engine finds what is in its
// database and puts each kind in order. This adds what only the app knows, which
// is its settings, its actions and the sessions that have no title, and says
// what comes first of all.
//
// Nothing here depends on the time or on what was typed before. So the same
// words give the same list again.

import type {
  MarkedText,
  SearchHit,
  SearchKind,
  SearchResults,
  Session,
} from "@goober/protocol";
import { Searchable, typedWords } from "./words.ts";

/** What there is a tab for. */
export type Kind = SearchKind | "setting";

/** In the order of the tabs. */
export const KINDS: readonly { id: Kind; label: string; one: string }[] = [
  { id: "session", label: "Sessions", one: "session" },
  { id: "message", label: "Messages", one: "message" },
  { id: "thread", label: "Threads", one: "thread" },
  { id: "project", label: "Projects", one: "project" },
  { id: "channel", label: "Channels", one: "channel" },
  { id: "agent", label: "Agents", one: "agent" },
  { id: "file", label: "Files", one: "file" },
  { id: "setting", label: "Settings", one: "setting" },
];

/** Something of the app itself: a setting, a page of them, or an action. */
export interface Entry {
  /** The same in every version. */
  id: string;
  kind: "setting" | "action";
  label: Searchable;
  /** Other words for it. */
  synonyms: readonly Searchable[];
  /** Where it is or what it does. */
  about: Searchable;
}

/** Whom one can ask, once there is somebody. */
export interface Asked {
  name: string;
  provider: string;
}

export type Row = { key: string } & (
  | {
      kind: SearchKind;
      hit: SearchHit;
      /** Null for one that has none, and for a message. */
      name: MarkedText | null;
    }
  | {
      kind: "setting" | "action";
      id: string;
      name: MarkedText;
      about: string;
      /** The other word for it that was typed, if its name has none of it. */
      known?: MarkedText | undefined;
    }
  /** Leads to all of a kind. */
  | { kind: "more"; of: Kind; total: number }
  /** For when nothing was found. */
  | { kind: "start"; text: string }
  | { kind: "assistant"; asked: Asked }
);

export interface Group {
  id: Kind | "best" | "recent" | "action" | "rest";
  /** Without one it needs no heading. */
  label?: string;
  rows: readonly Row[];
}

export interface Listing {
  groups: readonly Group[];
  /** How many there are, also those that are not in the list. */
  total: number;
}

export const EMPTY: Listing = { groups: [], total: 0 };

export const rowsOf = ({ groups }: Listing): Row[] =>
  groups.flatMap(({ rows }) => rows);

/**
 * The one that Return opens before anybody has chosen. Never one that begins
 * something, only because nothing better was found.
 */
export const firstOf = (listing: Listing): Row | undefined =>
  rowsOf(listing).find(
    ({ kind }) => kind !== "start" && kind !== "assistant" && kind !== "more",
  );

// How well something matches ------------------------------------------------------------

/**
 * Smaller is better, the first number before the second.
 *
 * 0. Its name begins with what was typed. Of these the shortest name is best:
 *    then the one that somebody is typing stays on top until it is complete.
 * 1. All the words are in its name.
 * 2. They are somewhere else.
 */
type Rank = readonly [0 | 1 | 2, number];

const REST: Rank = [2, 0];

function rankOf(
  words: readonly string[],
  names: readonly Searchable[],
): Rank | undefined {
  const begun = names.filter((name) => name.begins(words));
  if (begun.length > 0)
    return [0, Math.min(...begun.map(({ text }) => text.length))];
  return names.some((name) => name.hasAll(words)) ? [1, 0] : undefined;
}

const byRank = (a: Rank, b: Rank): number => a[0] - b[0] || a[1] - b[1];

type Ranked = { row: Row; rank: Rank };

/** An entry of the app, if it has all the words somewhere. */
function rankEntry(
  { id, kind, label, synonyms, about }: Entry,
  words: readonly string[],
): Ranked | undefined {
  const all = [label, ...synonyms, about];
  if (!words.every((word) => all.some((text) => text.has(word))))
    return undefined;
  // Its other names count as names once they are complete. Until then somebody
  // can be on the way to something of their own that begins like one.
  const complete = synonyms.filter((name) => name.is(words));
  const rank =
    rankOf(words, [label, ...complete]) ??
    (synonyms.some((name) => name.hasAll(words)) ? [1, 0] : REST);
  const known = label.hasAll(words)
    ? undefined
    : (complete[0] ?? synonyms.find((name) => name.hasAll(words)));
  const row: Row = {
    key: `${kind} ${id}`,
    kind,
    id,
    name: label.marked(words),
    about: about.text,
    known: known?.marked(words),
  };
  return { row, rank };
}

function rankHit(
  kind: SearchKind,
  hit: SearchHit,
  words: readonly string[],
): Ranked {
  // The handle of an agent is as good as its name.
  const names = [hit.title, kind === "agent" ? hit.excerpt : null];
  const texts = names.flatMap((name) =>
    name ? [new Searchable(name.text)] : [],
  );
  return {
    row: { key: `${kind} ${hit.id}`, kind, hit, name: hit.title },
    rank: rankOf(words, texts) ?? REST,
  };
}

// Sessions without a title ---------------------------------------------------------

const beginnings = new WeakMap<Session, Searchable>();

/** Kept, because there can be thousands and each key press looks through all. */
function beginningOf(session: Session): Searchable {
  const known = beginnings.get(session);
  if (known) return known;
  const text = new Searchable(session.first_words ?? "");
  beginnings.set(session, text);
  return text;
}

/** A session that the app knows, as the engine would have found it. */
export function sessionRow(
  session: Session,
  words: readonly string[] = [],
): Row {
  const { id, title, first_words, state, project_id, created_at } = session;
  const text = title && title !== "purged" ? title.text : first_words;
  const beginning = title ? undefined : beginningOf(session);
  return {
    key: `session ${id}`,
    kind: "session",
    name: text ? (beginning?.marked(words) ?? { text, marks: [] }) : null,
    hit: {
      id,
      title: null,
      excerpt: null,
      state,
      channel_id: null,
      project_id,
      session_id: null,
      session_title: null,
      session_first_words: first_words,
      thread_id: null,
      author: null,
      agent_id: null,
      created_at,
    },
  };
}

/**
 * The index has the title of a session and what is said in it, and no entry for
 * one that is only known by how it began. So those are found here.
 */
function untitled(
  sessions: Iterable<Session>,
  words: readonly string[],
): Ranked[] {
  const found: (Ranked & { created: number })[] = [];
  for (const session of sessions) {
    if (session.title || !session.first_words) continue;
    const rank = rankOf(words, [beginningOf(session)]);
    if (rank === undefined) continue;
    const row = sessionRow(session, words);
    found.push({ row, rank, created: session.created_at });
  }
  // The newest first. Two of the same moment are in the order of their ids.
  return found.sort(
    (a, b) =>
      a.rank[0] - b.rank[0] ||
      b.created - a.created ||
      (a.row.key < b.row.key ? 1 : -1),
  );
}

/** What the first message of such a session says is its name already. */
function saysTheName(
  { row }: Ranked,
  sessions: ReadonlySet<string | null>,
): boolean {
  if (row.kind !== "message") return false;
  const { author, thread_id, session_id, session_first_words, excerpt } =
    row.hit;
  if (author !== "user" || thread_id !== null || !session_first_words)
    return false;
  const name = session_first_words.replace(/\u2026$/, "");
  return sessions.has(session_id) && excerpt?.text.startsWith(name) === true;
}

// The list ----------------------------------------------------------------------------

/** What is most likely meant, of two that match as well. */
const ORDER = [
  "session",
  "project",
  "channel",
  "agent",
  "action",
  "setting",
  "thread",
  "file",
  "message",
] as const;
type Found = (typeof ORDER)[number];

/** Rows of a kind while there are others, and while there is only that one. */
const FEW = 4;
const ALONE = 10;
/** Rows of a kind that somebody narrowed the list to. As many as there can be. */
export const MOST = 50;

const labelOf = (kind: Found): string =>
  KINDS.find(({ id }) => id === kind)?.label ?? "Actions";

export function arrange({
  text,
  only,
  results,
  entries,
  sessions,
  asked,
}: {
  text: string;
  /** The kind that the list is narrowed to. */
  only: Kind | undefined;
  /** What the engine found. Without it, what the app finds by itself. */
  results: SearchResults | undefined;
  entries: readonly Entry[];
  sessions: Iterable<Session>;
  asked?: Asked | undefined;
}): Listing {
  const words = typedWords(text);
  if (words.length === 0) return EMPTY;
  const found = new Map<Found, { all: Ranked[]; total: number }>();
  const add = (kind: Found, all: Ranked[], total = all.length) => {
    if (all.length === 0 || (only !== undefined && kind !== only)) return;
    found.set(kind, { all, total });
  };

  const known = Map.groupBy(
    entries.flatMap((entry) => rankEntry(entry, words) ?? []),
    ({ row }) => row.kind as "setting" | "action",
  );
  for (const [kind, all] of known)
    add(
      kind,
      all.toSorted((a, b) => byRank(a.rank, b.rank)),
    );

  const begun = untitled(sessions, words);
  // Among messages alone, nothing else says what the first one says.
  const named = only === undefined ? begun : [];
  const names = new Set(named.map(({ row }) => idOf(row)));
  for (const kind of ORDER) {
    if (kind === "action" || kind === "setting") continue;
    const group = results?.groups.find((group) => group.kind === kind);
    const hits = (group?.hits ?? []).map((hit) => rankHit(kind, hit, words));
    const own = kind === "session" ? begun : [];
    const all = hits.filter((hit) => !saysTheName(hit, names));
    const total = (group?.total ?? 0) - (hits.length - all.length);
    // Those of the engine come first where both match as well, in its order.
    const merged = [...all, ...own].sort((a, b) => a.rank[0] - b.rank[0]);
    add(kind, merged, total + own.length);
  }

  const totals = [...found.values()].map(({ total }) => total);
  const total = totals.reduce((sum, each) => sum + each, 0);
  const groups: Group[] =
    only === undefined ? everyKind(found) : oneKind(found, only);
  // Only once everything was looked through.
  if (total === 0 && only === undefined && results) {
    const row: Row = { key: "start", kind: "start", text: text.trim() };
    groups.push({ id: "rest", rows: [row] });
  }
  if (asked)
    groups.push({
      id: "rest",
      rows: [{ key: "assistant", kind: "assistant", asked }],
    });
  return { groups, total };
}

const idOf = (row: Row): string | null => ("hit" in row ? row.hit.id : null);

function oneKind(
  found: ReadonlyMap<Found, { all: Ranked[] }>,
  only: Kind,
): Group[] {
  const all = found.get(only)?.all ?? [];
  if (all.length === 0) return [];
  const rows = all.slice(0, MOST).map(({ row }) => row);
  return [{ id: only, label: labelOf(only), rows }];
}

/** The best of all, and then a few of each kind. */
function everyKind(
  found: ReadonlyMap<Found, { all: Ranked[]; total: number }>,
): Group[] {
  const place = (kind: Found) => ORDER.indexOf(kind);
  const [best] = [...found]
    .flatMap(([kind, { all }]) => all.map((each) => ({ kind, ...each })))
    .sort((a, b) => byRank(a.rank, b.rank) || place(a.kind) - place(b.kind));
  if (best === undefined) return [];
  const rest = [...found].flatMap(([kind, { all, total }]) => {
    const left = all.filter(({ row }) => row.key !== best.row.key);
    const [first] = left;
    if (first === undefined) return [];
    return [{ kind, left, total, tier: first.rank[0] }];
  });
  rest.sort((a, b) => a.tier - b.tier || place(a.kind) - place(b.kind));
  const most = rest.length === 1 ? ALONE : FEW;
  return [
    { id: "best", label: "Best match", rows: [best.row] },
    ...rest.map(({ kind, left, total }): Group => {
      const rows = left.slice(0, most).map(({ row }) => row);
      const isInBest = kind === best.kind ? 1 : 0;
      if (kind !== "action" && total - isInBest > rows.length)
        rows.push({ key: `more ${kind}`, kind: "more", of: kind, total });
      return { id: kind, label: labelOf(kind), rows };
    }),
  ];
}
