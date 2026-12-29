// What a project is called that somebody makes for something they have written
// down: the beginning of that, in their own words.

import { parts } from "../shell/hidden.ts";
import { folderName } from "./slug.ts";
import { nameFromLink } from "./ticket.ts";

/** So much of it is still a name, and fits where names are shown. */
const LONGEST = 60;

const LINK = /https?:\/\/\S+/gi;
/** What belongs to the sentence around a link, and not to it. */
const AFTER_LINK = /[.,;:!?)\]}>"'”’]+$/u;
/** Whom it is for, or a skill that goes along. Both are for the message only. */
const FOR_THE_MESSAGE = /^(?:[@/][\p{L}\p{N}_-]+[,:]?(?:\s+|$))+/u;
/** It is for whoever reads the message, and says nothing about the work. */
const GREETING =
  /^(?:hi|hello|hey|good (?:morning|afternoon|evening))(?: (?:there|all|everyone|team))?[,.!]+\s+/iu;
/** A heading, a quotation, or an item of a list. */
const MARKS = /^(?:#{1,6}\s+|>\s*|[-*+•]\s+|\d{1,3}[.)]\s+|\[[ x]?\]\s+)+/iu;
/** Only where another sentence begins, or nothing: "v1.2" and "e.g. this" go on. */
const END = /[.!?…]+["'”’)]*(?=\s+["'“‘(]?\p{Lu}|\s*$)|[。！？]+/u;
/** More than a greeting. Not every language has a space between two words. */
const SAYS_SOMETHING = /\S\s+\S|\S{8}/u;
/** Nobody stops there. */
const LOOSE =
  /(?:\s+(?:an?|the|and|or|but|of|to|in|on|at|by|for|from|with|when|if|that|is|are))+$/iu;

/** Nobody sees these, so nobody means them in a name. Some words need theirs. */
const seen = (text: string): string =>
  parts(text, "\n\r\t")
    .map((part) => (typeof part === "string" ? part : " "))
    .join("");

/** The first sentence that says something: "Hi!" is none yet. */
function firstSentence(line: string): string {
  let said = "";
  for (let rest = line; rest !== ""; ) {
    const end = END.exec(rest);
    const stop = end === null ? rest.length : end.index + end[0].length;
    said += rest.slice(0, stop);
    if (SAYS_SOMETHING.test(said)) break;
    rest = rest.slice(stop);
  }
  return said;
}

/** Whole words, unless the first one is longer than that. */
function cut(name: string): string {
  const letters = [...name];
  if (letters.length <= LONGEST) return name;
  const short = letters.slice(0, LONGEST + 1).join("");
  const at = short.lastIndexOf(" ");
  if (at <= 0) return letters.slice(0, LONGEST).join("");
  return short.slice(0, at).replace(LOOSE, "");
}

/**
 * "The refund rounds down. It should round up." is "The refund rounds down". The link
 * of a ticket in it is the ticket, as in a name that is pasted. Undefined when there
 * is nothing in it that a project can be called.
 */
export function nameFromWork(text: string): string | undefined {
  const lines = seen(text)
    .replace(LINK, (link) => {
      const [after = ""] = AFTER_LINK.exec(link) ?? [];
      const itself = link.slice(0, link.length - after.length);
      return `${nameFromLink(itself) ?? ""}${after}`;
    })
    .split(/[\n\r]+/)
    .map((line) =>
      line
        .replaceAll(/\s+/g, " ")
        .trim()
        .replace(GREETING, "")
        .replace(FOR_THE_MESSAGE, "")
        .replace(GREETING, "")
        .replace(MARKS, "")
        .replaceAll(/[`*]+/g, "")
        // Git and the engine have a meaning of their own for these.
        .replaceAll(/-{2,}/g, "-")
        .replace(/^[-\s]+/, ""),
    );
  const isName = (text: string) => folderName(text) !== undefined;
  const line = lines.find(isName);
  if (line === undefined) return undefined;
  const name = cut(firstSentence(line).trim()).replace(
    /[\s.,;:!?…。！？-]+$/u,
    "",
  );
  return isName(name) ? name : undefined;
}
