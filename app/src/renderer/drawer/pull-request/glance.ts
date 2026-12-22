// What somebody sees of a pull request who only glances at it, made of what is known
// and of the time. The button in the top bar and the first line in the drawer both
// come from here, so they can't say different things.

import type { PrRead } from "@goober/protocol";
import { useTime } from "../../inbox/state.tsx";
import type { Known } from "./data/status.ts";
import type { MarkName } from "./marks.tsx";
import {
  agoWords,
  asOf,
  hasTime,
  isFresh,
  notNow,
  outcomeOf,
  shortWords,
} from "./words.ts";

export interface Glance {
  mark: MarkName;
  /** With little room. */
  word: string;
  /** All of it, for whoever points at it. */
  said: string;
  /** The same for whoever listens. It has the word in it, which others can see. */
  name: string;
  /** Only then may it look like the state of things. */
  isSure: boolean;
}

export interface Reading {
  read: PrRead;
  /** Nothing says that it is another one by now. */
  isFresh: boolean;
  /** And nobody has a reason to ask again. */
  isSure: boolean;
}

/** What was read, unless nobody can say when that was. */
export function readingOf(known: Known, now: number): Reading | undefined {
  const { status, problem, doubt } = known;
  if (status?.state !== "read" || !hasTime(status)) return undefined;
  const fresh =
    problem === undefined && doubt !== "long" && isFresh(status, now);
  return { read: status, isFresh: fresh, isSure: fresh && !doubt };
}

/**
 * Whoever talks to the Mac says what they see on a button, so its name has that. It
 * comes first, unless one of the sentences has it anyway.
 */
function inWords(word: string, sentences: string[]) {
  const others = sentences.filter((it) => !word.includes(it));
  const has = others.some((it) => it.includes(word));
  const name = (has ? others : [word, ...others]).join(". ");
  return { word, said: sentences.join(". "), name };
}

/** Nothing where there is no pull request to look for, or nobody has said yes. */
export function glanceOf(known: Known, now: number): Glance | undefined {
  const { status } = known;
  if (status === undefined || status.state === "off") return undefined;
  const reading = readingOf(known, now);
  if (reading) return ofReading(reading, now);
  if (status.state === "problem") {
    if (status.asked === null) return undefined;
    const words = inWords("Unknown", [status.problem.message]);
    return { mark: "unknown", ...words, isSure: false };
  }
  const words = inWords("Looking", ["Looking for the pull request"]);
  return { mark: "looking", ...words, isSure: false };
}

function ofReading({ read, isFresh, isSure }: Reading, now: number): Glance {
  const { read_at } = read.freshness;
  const holds = read.pull_request?.holds ?? [];
  const word = shortWords(read);
  const said = [read.summary, ...holds];
  if (isFresh)
    return {
      mark: outcomeOf(read),
      ...inWords(word, [...said, `Read ${agoWords(read_at, now)}`]),
      isSure,
    };
  const { note } = read.freshness;
  return {
    mark: "old",
    ...inWords(word + notNow(read, now), [
      ...said,
      `As of ${asOf(read_at, now)}`,
      ...(note ? [note] : []),
    ]),
    isSure,
  };
}

/**
 * The time, for as long as somebody looks. It goes on every half minute, and with
 * every answer that comes in between.
 */
export function useNow(): number {
  useTime();
  return Date.now();
}
