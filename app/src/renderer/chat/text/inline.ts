// What stands within a line of Markdown: emphasis, code, links. See markdown.ts
// for what this is made for and what it never does.
//
// Every character is looked at a limited number of times, whatever the text is.
// Where that needs a limit, what is beyond it stays as it was written.

import { externalAddress } from "../../../preload/address.ts";
import { HIDDEN_CLASS } from "../../shell/hidden.ts";
import { closing, handleAt } from "../data/mentions.ts";

export type Inline =
  | string
  | { kind: "break" }
  | { kind: "code"; text: string }
  | { kind: "strong" | "em" | "del"; inside: readonly Inline[] }
  /** `name` is how it was written, without the `@`. */
  | { kind: "mention"; name: string }
  | Link;

/** Also a picture, which is never loaded. */
export interface Link {
  kind: "link" | "picture";
  /** As it was written. */
  address: string;
  /** Where it leads. Undefined when the app does not open such an address. */
  href: string | undefined;
  /** None when the address stands for itself. */
  inside: readonly Inline[];
}

/** How deep emphasis can be in emphasis. More would be no help to anybody. */
const DEEPEST = 8;
/** Marks to look back at for the one that belongs to this one. */
const LOOK_BACK = 12;
/** Longer than any address that is opened, with a title after it. */
const LONGEST_TARGET = 3_000;
/** Brackets in each other within an address. */
const MOST_OPEN = 8;

/** Some marks that can begin or end emphasis, and what is left of them. */
interface Marks {
  mark: string;
  count: number;
  opens: boolean;
  closes: boolean;
}

type Item = Inline | Marks;

const isMarks = (item: Item): item is Marks =>
  typeof item !== "string" && "mark" in item;

const SPECIAL = /[\\`*_~[\]@<&\n]|!\[|https:\/\//g;
const ENTITY = /&(amp|lt|gt|quot|apos|nbsp|#39);/y;
const ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
  "#39": "'",
};
const ANGLED = /<([A-Za-z][A-Za-z0-9+.-]{1,31}:[^\s<>]*)>/y;
/** A character that nobody sees ends an address, as a space does. */
const BARE = new RegExp(
  `https://[^\\s<>"\`[\\]\\p{Cc}\\p{Cn}\\p{Co}\\p{Cs}${HIDDEN_CLASS}]+`,
  "uy",
);
const PUNCTUATION = /^[!-/:-@[-`{-~]/;
const WIDE_PUNCTUATION = /[\p{P}\p{S}]/u;
const LETTER = /[\p{L}\p{N}]$/u;

export function inline(text: string): readonly Inline[] {
  const items: Item[] = [];
  /** Where in `items` a bracket stands that a link or picture can begin at. */
  const brackets: { at: number; picture: boolean; dead: boolean }[] = [];
  const unclosed = new Set<number>();
  let from = 0;
  const take = (to: number, next: number) => {
    if (to > from) items.push(text.slice(from, to));
    from = next;
    SPECIAL.lastIndex = next;
  };

  SPECIAL.lastIndex = 0;
  for (let found = SPECIAL.exec(text); found; found = SPECIAL.exec(text)) {
    const { 0: each, index: at } = found;
    const past = at + each.length;
    switch (each) {
      case "\\": {
        if (text[past] === "\n") {
          take(at, past);
        } else if (PUNCTUATION.test(text.slice(past, past + 1))) {
          take(at, past + 1);
          items.push(text.charAt(past));
        }
        break;
      }
      case "\n":
        take(at, past);
        items.push({ kind: "break" });
        break;
      case "`": {
        let length = 1;
        while (text[at + length] === "`") length++;
        SPECIAL.lastIndex = at + length;
        if (unclosed.has(length)) break;
        const end = closing(text, at + length, length);
        if (end === undefined) {
          unclosed.add(length);
          break;
        }
        take(at, end);
        items.push({
          kind: "code",
          text: codeIn(text.slice(at + length, end - length)),
        });
        break;
      }
      case "*":
      case "_":
      case "~": {
        let length = 1;
        while (text[at + length] === each) length++;
        take(at, at + length);
        items.push(marksAt(text, at, each, length));
        break;
      }
      case "![":
      case "[":
        take(at, past);
        brackets.push({
          at: items.length,
          picture: each === "![",
          dead: false,
        });
        items.push(each);
        break;
      case "]": {
        const open = brackets.pop();
        const target =
          open && !open.dead && text[past] === "("
            ? targetAt(text, past + 1)
            : undefined;
        if (open === undefined || target === undefined) break;
        take(at, target.end);
        const inside = emphasize(items.splice(open.at).slice(1));
        items.push({
          kind: open.picture ? "picture" : "link",
          address: target.address,
          href: externalAddress(target.address),
          inside: open.picture ? onlyText(inside) : unlinked(inside),
        });
        // There is no link in a link.
        if (!open.picture) for (const each of brackets) each.dead = true;
        break;
      }
      case "@": {
        const name = handleAt(text, at);
        if (name === undefined) break;
        take(at, past + name.length);
        items.push({ kind: "mention", name });
        break;
      }
      case "<": {
        ANGLED.lastIndex = at;
        const address = ANGLED.exec(text)?.[1];
        if (address === undefined) break;
        take(at, ANGLED.lastIndex);
        items.push(bare(address));
        break;
      }
      case "&": {
        ENTITY.lastIndex = at;
        const name = ENTITY.exec(text)?.[1];
        if (name === undefined) break;
        take(at, ENTITY.lastIndex);
        items.push(ENTITIES[name] ?? "");
        break;
      }
      default: {
        // An address. In the middle of a word it is none.
        if (LETTER.test(text.slice(Math.max(0, at - 2), at))) break;
        BARE.lastIndex = at;
        const address = trimmed(BARE.exec(text)?.[0] ?? "");
        if (externalAddress(address) === undefined) {
          // Not once more from the middle of it.
          SPECIAL.lastIndex = Math.max(past, BARE.lastIndex);
          break;
        }
        take(at, at + address.length);
        items.push(bare(address));
      }
    }
  }
  take(text.length, text.length);
  return emphasize(items);
}

const bare = (address: string): Link => ({
  kind: "link",
  address,
  href: externalAddress(address),
  inside: [],
});

/** One space at each end is there to set off a backtick. */
function codeIn(text: string): string {
  const line = text.replaceAll("\n", " ");
  return /^ .*\S.* $/.test(line) ? line.slice(1, -1) : line;
}

/** Without what ends the sentence that the address is in. */
function trimmed(address: string): string {
  let end = address.length;
  let open = 0;
  for (const each of address)
    if (each === "(") open++;
    else if (each === ")") open--;
  for (; end > 0; end--) {
    const last = address.charAt(end - 1);
    if (last === ")" && open < 0) open++;
    else if (!/[.,;:!?'*_~]/.test(last)) break;
  }
  return address.slice(0, end);
}

/** The address, and perhaps a title, after `](`. */
function targetAt(
  text: string,
  from: number,
): { address: string; end: number } | undefined {
  const last = Math.min(text.length, from + LONGEST_TARGET);
  const blank = (at: number) => /\s/.test(text.charAt(at));
  let at = from;
  const skip = () => {
    while (at < last && blank(at)) at++;
  };
  let address = "";
  const read = (ends: (each: string) => boolean): void => {
    for (; at < last; at++) {
      let each = text.charAt(at);
      if (ends(each)) return;
      const next = text.charAt(at + 1);
      if (each === "\\" && PUNCTUATION.test(next)) {
        each = next;
        at++;
      }
      address += each;
    }
  };
  skip();
  if (text[at] === "<") {
    at++;
    read((each) => each === ">" || each === "\n");
    if (text[at] !== ">") return undefined;
    at++;
  } else {
    let open = 0;
    read((each) => {
      if (each === "(") open++;
      if (each === ")") open--;
      return open < 0 || open > MOST_OPEN || /\s/.test(each);
    });
    if (open > MOST_OPEN) return undefined;
  }
  skip();
  const quote = text.charAt(at);
  if (quote === '"' || quote === "'") {
    // The title is somebody's text in a tooltip, so nobody sees it. It goes.
    const end = text.indexOf(quote, at + 1);
    if (end < 0 || end >= last) return undefined;
    at = end + 1;
    skip();
  }
  return at < last && text[at] === ")" ? { address, end: at + 1 } : undefined;
}

/** By the rules of CommonMark: it depends on what is at either side. */
function marksAt(text: string, at: number, mark: string, count: number): Marks {
  const before = text.slice(Math.max(0, at - 2), at);
  const last = [...before].at(-1) ?? " ";
  const next = String.fromCodePoint(text.codePointAt(at + count) ?? 0x20);
  const [blankBefore, blankAfter] = [/\s/.test(last), /\s/.test(next)];
  const [signBefore, signAfter] = [
    WIDE_PUNCTUATION.test(last),
    WIDE_PUNCTUATION.test(next),
  ];
  const left = !blankAfter && (!signAfter || blankBefore || signBefore);
  const right = !blankBefore && (!signBefore || blankAfter || signAfter);
  if (mark === "~") {
    // One alone is mostly meant as "about".
    return {
      mark,
      count,
      opens: left && count === 2,
      closes: right && count === 2,
    };
  }
  const word = mark === "_";
  return {
    mark,
    count,
    opens: left && (!word || !right || signBefore),
    closes: right && (!word || !left || signAfter),
  };
}

/** Put the marks together that belong together. The others are text. */
function emphasize(items: readonly Item[]): Inline[] {
  const done: Item[] = [];
  /** Where in `done` marks stand that can still begin something. */
  const openers: number[] = [];
  const depths = new Map<Inline, number>();
  const depth = (inside: readonly Item[]) =>
    inside.reduce(
      (most, each) =>
        typeof each === "string" || isMarks(each)
          ? most
          : Math.max(most, depths.get(each) ?? 0),
      0,
    ) + 1;

  for (const item of items) {
    if (typeof item === "string" || !isMarks(item)) {
      done.push(item);
      continue;
    }
    const closer = { ...item };
    while (closer.closes && closer.count > 0) {
      const at = openerFor(closer, done, openers);
      if (at === undefined) break;
      const opener = done[at] as Marks;
      const inside = done.slice(at + 1);
      const deep = depth(inside);
      if (deep > DEEPEST) break;
      const used = Math.min(closer.count, opener.count) >= 2 ? 2 : 1;
      done.length = at + 1;
      while ((openers.at(-1) ?? -1) > at) openers.pop();
      opener.count -= used;
      closer.count -= used;
      if (opener.count === 0) {
        done.pop();
        openers.pop();
      }
      const node: Inline = {
        kind: closer.mark === "~" ? "del" : used === 2 ? "strong" : "em",
        inside: settle(inside),
      };
      depths.set(node, deep);
      done.push(node);
    }
    if (closer.count === 0) continue;
    if (closer.opens) openers.push(done.length);
    done.push(closer);
  }
  return settle(done);
}

function openerFor(
  closer: Marks,
  done: readonly Item[],
  openers: readonly number[],
): number | undefined {
  for (const at of openers.slice(-LOOK_BACK).reverse()) {
    const opener = done[at] as Marks;
    if (opener.mark !== closer.mark) continue;
    // `*a**b*` is not a strange way to write `*a*` and `*b*`.
    const both = opener.closes || closer.opens;
    const sum = opener.count + closer.count;
    const odd = opener.count % 3 !== 0 || closer.count % 3 !== 0;
    if (both && sum % 3 === 0 && odd && closer.mark !== "~") continue;
    return at;
  }
  return undefined;
}

/** What is left of the marks becomes text, and text beside text one. */
function settle(items: readonly Item[]): Inline[] {
  const found: Inline[] = [];
  for (const item of items) {
    const each =
      typeof item !== "string" && isMarks(item)
        ? item.mark.repeat(item.count)
        : item;
    const last = found.at(-1);
    if (typeof each === "string" && typeof last === "string")
      found[found.length - 1] = last + each;
    else if (each !== "") found.push(each);
  }
  return found;
}

/** Without any marks, links or mentions. */
export function textOf(inside: readonly Inline[]): string {
  let text = "";
  for (const each of inside) {
    if (typeof each === "string") text += each;
    else if (each.kind === "break") text += "\n";
    else if (each.kind === "code") text += each.text;
    else if (each.kind === "mention") text += `@${each.name}`;
    else if ("address" in each && each.inside.length === 0)
      text += each.address;
    else text += textOf(each.inside);
  }
  return text;
}

/**
 * An address in the words of a link leads nowhere itself. It is only what
 * somebody wants the reader to see.
 */
const unlinked = (inside: readonly Inline[]): readonly Inline[] =>
  inside.map((each) => {
    if (typeof each === "string" || !("inside" in each)) return each;
    if ("address" in each) return textOf([each]);
    return { ...each, inside: unlinked(each.inside) };
  });

const onlyText = (inside: readonly Inline[]): readonly Inline[] => {
  const text = textOf(inside);
  return text === "" ? [] : [text];
};
