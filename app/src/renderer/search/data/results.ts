// What the list shows, and in which order. The engine finds what is in its
// database and puts each kind in order. This adds what only the app knows, which
// is its settings, its actions and the sessions that have no title, and says
// what comes first of all.
//
// Nothing here depends on the time or on what was typed before. So the same
// words give the same list again.

import type {
  MarkedText,
  Project,
  SearchHit,
  SearchKind,
  SearchResults,
} from "@goober/protocol";
import {
  agentRow,
  channelRow,
  type Known,
  namesOf,
  projectRow,
  sessionRow,
} from "./known.ts";
import { Searchable, typedWords } from "./words.ts";

/** What there is a tab for. */
export type Kind = SearchKind | "setting";

/** In the order of the tabs. */
export const KINDS: readonly { id: Kind; label: string; one: string }[] = [
  { id: "session", label: "Sessions", one: "session" },
  { id: "message", label: "Messages", one: "message" },
  { id: "thread", label: "Threads", one: "thread" },
  { id: "plan_document", label: "Plans", one: "plan" },
  { id: "project", label: "Projects", one: "project" },
  { id: "channel", label: "Channels", one: "channel" },
  { id: "agent", label: "Agents", one: "agent" },
  { id: "file", label: "Files", one: "file" },
  { id: "setting", label: "Settings", one: "setting" },
];

/**
 * What the engine is asked for. A newer one can know kinds that this has no row
 * for, and those would be missing in the list and in how many there are.
 */
export const ENGINE_KINDS: readonly SearchKind[] = KINDS.flatMap(({ id }) =>
  id === "setting" ? [] : [id],
);

/** What only the app knows of. */
type EntryKind = "setting" | "action" | "running";

/**
 * Something of the app itself: a setting, a page of them, or an action. Or a
 * terminal or a coding tool that runs, which the engine has no words of.
 */
export interface Entry {
  /** The same in every version, or as long as it runs. */
  id: string;
  kind: EntryKind;
  label: Searchable;
  /** Other words for it. */
  synonyms: readonly Searchable[];
  /** Where it is or what it does. */
  about: Searchable;
  /** `about` is an explanation. It has words of much else, and isn't looked through. */
  explains?: boolean;
  /** A page of settings, and not one of them. */
  isPage?: boolean;
  /**
   * What the user calls the thing that its own name ends with, or that it runs in.
   */
  of?: Searchable;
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
      kind: EntryKind;
      id: string;
      name: MarkedText;
      about: MarkedText;
      /** The other word for it that was typed, if its name has none of it. */
      known?: MarkedText | undefined;
    }
  /** Leads to all of a kind. */
  | { kind: "more"; of: Kind; total: number }
  /** The same words in what the files of a project say, and not in their names. */
  | { kind: "inside"; text: string; in: Inside }
  /** For when nothing was found. */
  | { kind: "start"; text: string }
  | { kind: "assistant"; asked: Asked }
);

/** A project whose files can be looked through, and where that is shown. */
export interface Inside {
  project: Project;
  session: string;
}

export interface Group {
  id: Kind | "best" | "recent" | "action" | "running" | "meant" | "rest";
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
export const firstOf = (listing: Listing): Row | undefined => {
  const rows = rowsOf(listing);
  return (
    rows.find(
      ({ kind }) =>
        kind !== "start" &&
        kind !== "assistant" &&
        kind !== "more" &&
        kind !== "inside",
    ) ?? rows.find(({ kind }) => kind === "inside")
  );
};

// How well something matches ------------------------------------------------------------

/**
 * Smaller is better, the first number before the second.
 *
 * 0. Its name begins with what was typed. Of these the shortest name is best:
 *    then the one that somebody is typing stays on top until it is complete.
 * 1. All the words are in its name.
 * 2. They are somewhere else.
 * 3. They are what the user calls the thing that it is for. Whoever types only
 *    that wants the thing, or what was said about it.
 */
type Rank = readonly [0 | 1 | 2 | 3, number];

const REST: Rank = [2, 0];
const LAST: Rank = [3, 0];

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

/** The entries of the app that have all the words somewhere, the best first. */
function rankEntries(
  entries: readonly Entry[],
  words: readonly string[],
): ReadonlyMap<EntryKind, Ranked[]> {
  // "Limit" is another word for one setting and in the name of others. Then the
  // name says more, or somebody who means money gets the number of builds. A
  // project can be called anything, and changes nothing about that.
  const isInName = entries.some(({ label, of }) => !of && label.hasAll(words));
  const found = entries.flatMap((entry) => {
    const ranked = rankEntry(entry, words, isInName);
    if (ranked === undefined) return [];
    // A word that is in many names means the place that has all of them.
    const isNamed = entry.label.hasAll(words);
    const by = isNamed ? (entry.isPage ? 0 : 1) : 2;
    const isBegun =
      ranked.rank !== LAST &&
      entry.label.begins(words) &&
      !entry.label.is(words);
    return [{ ...ranked, by, isBegun }];
  });
  // The shortest name is on top only once it is complete. Until then they stay
  // as the app has them: "New session" is before "New agent" everywhere.
  const begun = found.filter(({ isBegun }) => isBegun);
  const shortest = Math.min(...begun.map(({ rank }) => rank[1]));
  const ranked = found.map((each) =>
    each.isBegun ? { ...each, rank: [0, shortest] as const } : each,
  );
  ranked.sort((a, b) => byRank(a.rank, b.rank) || a.by - b.by);
  return Map.groupBy(ranked, ({ row }) => row.kind as EntryKind);
}

function rankEntry(
  { id, kind, label, synonyms, about, explains, of }: Entry,
  words: readonly string[],
  isInName: boolean,
): Ranked | undefined {
  const all = [label, ...synonyms, ...(explains ? [] : [about])];
  if (!words.every((word) => all.some((text) => text.has(word))))
    return undefined;
  // Its other names count as names once they are complete. Until then somebody
  // can be on the way to something of their own that begins like one.
  const complete = synonyms.filter((name) => name.is(words));
  const rank =
    rankOf(words, [label, ...(isInName ? [] : complete)]) ??
    (synonyms.some((name) => name.hasAll(words)) ? [1, 0] : REST);
  // Of what runs, the other name is that of its tool, which is said anyway.
  const isSaid = label.hasAll(words) || kind === "running";
  const known = isSaid
    ? undefined
    : (complete[0] ?? synonyms.find((name) => name.hasAll(words)));
  const row: Row = {
    key: `${kind} ${id}`,
    kind,
    id,
    name: label.marked(words),
    // Only where nothing else says why it is in the list.
    about: about.marked(known || label.hasAll(words) ? [] : words),
    known: known?.marked(words),
  };
  // The name of what runs doesn't end with that of its project.
  const isOnlyOf =
    of?.hasAll(words) && !(kind === "running" && label.hasAll(words));
  return { row, rank: isOnlyOf ? LAST : rank };
}

/** The entries that somebody meant whose finger slipped, the best first. */
function meantEntries(
  entries: readonly Entry[],
  words: readonly string[],
): Row[] {
  const found = entries.flatMap((entry) => {
    const names = [entry.label, ...entry.synonyms];
    const meant = words.flatMap((word) => {
      if (names.some((name) => name.has(word))) return [word];
      const all = names.flatMap((name) => name.meantBy(word) ?? []);
      return all.slice(0, 1);
    });
    if (meant.length < words.length) return [];
    return rankEntry(entry, meant, true) ?? [];
  });
  // Not by the length of the name, which nobody is typing.
  found.sort((a, b) => a.rank[0] - b.rank[0]);
  return found.map(({ row }) => row);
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

// What the app finds by itself --------------------------------------------------------

/**
 * The index has the title of a session and what is said in it, and no entry for
 * one that is only known by how it began. So those are always found here, and
 * everything else that has a name only while the engine says nothing.
 */
function byName(
  known: Known,
  words: readonly string[],
  isAlone: boolean,
): ReadonlyMap<Found, Ranked[]> {
  type Thing = Parameters<typeof namesOf>[0];
  const find = <T extends Thing>(
    all: Iterable<T>,
    toRow: (it: T, words: readonly string[]) => Row,
  ): Ranked[] => {
    const found: (Ranked & { created: number })[] = [];
    for (const it of all) {
      const rank = rankOf(words, namesOf(it));
      if (rank === undefined) continue;
      const created = "created_at" in it ? it.created_at : 0;
      found.push({ row: toRow(it, words), rank, created });
    }
    // The newest first. Ids begin with the time as well.
    return found.sort(
      (a, b) =>
        a.rank[0] - b.rank[0] ||
        b.created - a.created ||
        (a.row.key < b.row.key ? 1 : -1),
    );
  };
  const { sessions, projects, channels, agents } = known;
  if (!isAlone) {
    const untitled = [...sessions.values()].filter(({ title }) => !title);
    return new Map([["session", find(untitled, sessionRow)]]);
  }
  return new Map([
    ["session", find(sessions.values(), sessionRow)],
    ["project", find(projects.values(), projectRow)],
    ["channel", find(channels.values(), channelRow)],
    ["agent", find(agents.values(), agentRow)],
  ]);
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
  "running",
  "project",
  "channel",
  "agent",
  "plan_document",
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
  kind === "running"
    ? "Running"
    : (KINDS.find(({ id }) => id === kind)?.label ?? "Actions");

/** There is no tab with all of these. */
const hasNoTab = (kind: Found): kind is "action" | "running" =>
  kind === "action" || kind === "running";

export function arrange({
  text,
  only,
  results,
  entries,
  known,
  inside,
  asked,
}: {
  text: string;
  /** The kind that the list is narrowed to. */
  only: Kind | undefined;
  /** What the engine found. Without it, what the app finds by itself. */
  results: SearchResults | undefined;
  entries: readonly Entry[];
  known: Known;
  inside?: Inside | undefined;
  asked?: Asked | undefined;
}): Listing {
  const words = typedWords(text);
  if (words.length === 0) return EMPTY;
  const found = new Map<Found, { all: Ranked[]; total: number }>();
  const add = (kind: Found, all: Ranked[], total = all.length) => {
    if (all.length === 0 || (only !== undefined && kind !== only)) return;
    found.set(kind, { all, total });
  };

  for (const [kind, all] of rankEntries(entries, words)) add(kind, all);

  const byApp = byName(known, words, results === undefined);
  // Among messages alone, nothing else says what the first one says.
  const named = only === undefined ? (byApp.get("session") ?? []) : [];
  const names = new Set(named.map(({ row }) => idOf(row)));
  for (const kind of ORDER) {
    if (hasNoTab(kind) || kind === "setting") continue;
    const group = results?.groups.find((group) => group.kind === kind);
    const hits = (group?.hits ?? []).map((hit) => rankHit(kind, hit, words));
    const own = byApp.get(kind) ?? [];
    const all = hits.filter((hit) => !saysTheName(hit, names));
    const total = (group?.total ?? 0) - (hits.length - all.length);
    // Those of the engine come first where both match as well, in its order.
    const merged = [...all, ...own].sort((a, b) => a.rank[0] - b.rank[0]);
    add(kind, merged, total + own.length);
  }

  const totals = [...found.values()].map(({ total }) => total);
  let total = totals.reduce((sum, each) => sum + each, 0);
  const groups: Group[] =
    only === undefined ? everyKind(found) : oneKind(found, only);
  // Only once everything was looked through. The settings need no engine.
  const rest: Row[] = [];
  if (inside && (results || total > 0) && (only ?? "file") === "file")
    rest.push({ key: "inside", kind: "inside", text, in: inside });
  if (total === 0 && (results || only === "setting")) {
    const own = only ? entries.filter(({ kind }) => kind === only) : entries;
    const rows = meantEntries(own, words).slice(0, FEW);
    total = rows.length;
    if (total > 0) groups.push({ id: "meant", label: "Did you mean", rows });
    if (only === undefined)
      rest.push({ key: "start", kind: "start", text: text.trim() });
  }
  if (asked) rest.push({ key: "assistant", kind: "assistant", asked });
  if (rest.length > 0) groups.push({ id: "rest", rows: rest });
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
      if (!hasNoTab(kind) && total - isInBest > rows.length)
        rows.push({ key: `more ${kind}`, kind: "more", of: kind, total });
      return { id: kind, label: labelOf(kind), rows };
    }),
  ];
}
