// The comments of a folder as they are shown: what the engine has, and in place of
// some of these what the user is writing right now.

import type {
  CompareWith,
  ReviewComment,
  ReviewList,
  ReviewPlace,
  ReviewSend,
} from "@goober/protocol";
import type { Row } from "../../files/data/lines.ts";
import { type Picked, pick, rowBelow, rowOf } from "../../files/data/picked.ts";
import type { Placed } from "../../files/data/places.ts";
import type { Writing } from "./pad.ts";

export interface Item {
  /** The same before and after the engine has it. */
  key: string;
  place: ReviewPlace;
  /** Undefined until the engine has it. */
  comment: ReviewComment | undefined;
  /** Undefined when nobody writes. */
  writing: Writing | undefined;
}

const orderOf = ({ side, start_line, end_line }: ReviewPlace) => [
  start_line,
  end_line,
  Number(side === "new"),
];

/** By their files, and in each of these by their lines, as the engine has them. */
export function byPlace(a: ReviewPlace, b: ReviewPlace): number {
  if (a.path !== b.path) return a.path < b.path ? -1 : 1;
  const other = orderOf(b);
  const by = orderOf(a).map((it, at) => it - (other[at] ?? 0));
  return by.find((it) => it !== 0) ?? 0;
}

const keyOf = ({ client_id, id }: ReviewComment): string => client_id ?? id;

export function itemsOf(
  comments: readonly ReviewComment[],
  writings: readonly Writing[],
): Item[] {
  const items: Item[] = [];
  for (const comment of comments) {
    const isWritten = writings.some(
      ({ stored, client }) =>
        stored?.id === comment.id || client === comment.client_id,
    );
    if (isWritten) continue;
    const { id, place } = comment;
    const known = keyOf(comment);
    // Another window has changed it while somebody wrote here. What is written here
    // is another comment since then, and its field has kept the name.
    const isTaken = writings.some(({ key }) => key === known);
    const key = isTaken ? id : known;
    items.push({ key, place, comment, writing: undefined });
  }
  for (const writing of writings) {
    const { key, place, stored } = writing;
    // What it is now, and not what it was when somebody began to write.
    const comment = comments.find(({ id }) => id === stored?.id) ?? stored;
    items.push({ key, place, comment, writing });
  }
  return items.sort((a, b) => byPlace(a.place, b.place));
}

/** Whether it goes with the next send. What says nothing isn't there yet. */
export const isDraft = ({ comment, writing }: Item): boolean =>
  writing !== undefined && writing.text !== comment?.body
    ? writing.text.trim() !== ""
    : comment?.state === "draft";

const AFTER = {
  queued: "queued",
  sent: "sent",
  cancelled: "draft",
  returned_to_draft: "draft",
} as const satisfies Record<ReviewSend["state"], ReviewComment["state"]>;

/**
 * The list once this has become of a send, until the engine says so itself. `goes`
 * are those that are in it. One that is further than that stays as it is.
 */
export function withSend(
  list: ReviewList,
  send: ReviewSend,
  goes: ReadonlySet<string>,
): ReviewList {
  const { id: send_id } = send;
  const state = AFTER[send.state];
  const comments = list.comments.map((it) => {
    const isNew = it.state === "draft" && goes.has(it.id);
    const isIn =
      it.send_id === send_id &&
      (it.state === "queued" || (it.state === "sent" && state === "draft"));
    return isNew || isIn ? { ...it, state, send_id } : it;
  });
  const others = list.sends.filter(({ id }) => id !== send_id);
  return { ...list, comments, sends: [send, ...others] };
}

/** What it says. */
export const textOf = ({ comment, writing }: Item): string =>
  writing?.text ?? comment?.body ?? "";

/** What is on display, for the lines of a comment to be found in it. */
export interface Shown {
  rows: readonly Row[];
  /** What it is compared with. Undefined for a whole file. */
  compare: CompareWith | undefined;
}

/** Where it goes between the rows, and which of them it is about. */
export function placeIn(
  { rows, compare }: Shown,
  { place, comment, writing }: Item,
): Placed {
  const { side, end_line: end } = place;
  const isOther = isElsewhere(place, compare);
  const after = rowBelow(rows, { side: isOther ? "new" : side, end });
  const isChanged =
    writing?.isOpen !== true &&
    (comment?.lines === "changed" || comment?.lines === "file_missing");
  return {
    after,
    about: isChanged ? undefined : rowsOf({ rows, compare }, place),
  };
}

/** The lines of another commit have other numbers. */
const isElsewhere = (
  { side, compare: with_ }: ReviewPlace,
  compare: CompareWith | undefined,
): boolean => side === "old" && with_ !== compare;

function rowsOf(
  { rows, compare }: Shown,
  place: ReviewPlace,
): [number, number] | undefined {
  if (isElsewhere(place, compare)) return undefined;
  const { side, start_line, end_line } = place;
  const [first, last] = [start_line, end_line].map((number) =>
    rowOf(rows, { side, number }),
  );
  return first === undefined || last === undefined ? undefined : [first, last];
}

/**
 * The lines with the numbers of a comment, whatever they say now. Undefined when
 * not all of them are on display.
 */
export function linesNow(shown: Shown, place: ReviewPlace): Picked | undefined {
  const at = rowsOf(shown, place);
  const lines = at && pick(shown.rows, ...at);
  return lines?.end === place.end_line ? lines : undefined;
}
