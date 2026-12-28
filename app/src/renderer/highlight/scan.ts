// What each piece of a line of code is, for its colour. It goes over a line once
// from left to right and knows what the line before has left open, such as a
// comment. It is not a compiler: what it doesn't know has no colour, and nothing
// is ever left out or put in.
//
// The code comes from anybody. So there is no pattern in here that could take
// long, and the steps are counted.

import type { Language, Quote } from "./languages.ts";

/** Each has a colour and a class of its own: see highlight.css. */
export const KINDS = [
  "keyword",
  "string",
  "type",
  "tag",
  "call",
  "number",
  "comment",
  "added",
  "removed",
] as const;

export type Kind = (typeof KINDS)[number];

export interface Span {
  start: number;
  end: number;
  kind: Kind;
}

/** What the next line begins in. Undefined is nothing in particular. */
export type Open =
  | {
      readonly what: "quote";
      readonly quote: Quote;
      readonly depth: number;
      readonly under: Open | undefined;
    }
  /** Code inside of a text, or of a tag. */
  | {
      readonly what: "hole";
      readonly depth: number;
      readonly under: Open | undefined;
    }
  /** Between `<` and `>`. */
  | {
      readonly what: "tag";
      readonly closes: boolean;
      readonly under: Open | undefined;
    }
  /** Text between two tags. */
  | { readonly what: "children"; readonly under: Open | undefined }
  /** Text up to a line that is exactly this. */
  | { readonly what: "until"; readonly line: string }
  /** Text for as long as the lines are set in further than this. */
  | { readonly what: "deeper"; readonly than: number }
  /** The same command goes on. */
  | { readonly what: "command" };

/** Characters of a line. A longer one is nothing that somebody has written. */
export const LONGEST_LINE = 2_000;

/** For each character. It takes two at most. */
const STEPS = 4;

class TooMany extends Error {}

const isDigit = (char: string | undefined): boolean =>
  char !== undefined && char >= "0" && char <= "9";

const isLetter = (char: string | undefined): boolean =>
  char !== undefined &&
  ((char >= "a" && char <= "z") ||
    (char >= "A" && char <= "Z") ||
    char === "_" ||
    char > "\u{7f}");

export const isSpace = (char: string | undefined): boolean =>
  char === " " || char === "\t" || char === "\r";

export class Scan {
  readonly text: string;
  readonly language: Language;
  readonly spans: Span[] = [];
  open: Open | undefined;
  at = 0;
  /** The last character that is no space. */
  last = "";
  /** After "=" or "return" there comes a value, and after a name there doesn't. */
  wantsValue = true;
  /** For whoever has to look ahead in vain only once. */
  gaveUp = false;
  /** For a shell: the next word is a program. */
  isCommand = true;
  /** For a style sheet: this is behind the name of a property. */
  isValue = false;
  /** What the next line will be in, although this one isn't. */
  after: Open | undefined;
  steps = 0;
  readonly #most: number;

  constructor(text: string, language: Language, open: Open | undefined) {
    this.text = text;
    this.language = language;
    this.open = open;
    this.#most = STEPS * text.length + 64;
  }

  step(): void {
    if (++this.steps > this.#most) throw new TooMany();
  }

  /** From here up to `end` it is this. */
  take(end: number, kind: Kind | undefined, start = this.at): void {
    if (kind !== undefined && end > start)
      this.spans.push({ start, end, kind });
    this.last = this.text[end - 1] ?? "";
    this.at = end;
  }

  isWord(char: string | undefined): boolean {
    return (
      isLetter(char) ||
      isDigit(char) ||
      (char !== undefined && this.language.letters.includes(char))
    );
  }

  /** Where the word ends that `from` is in. */
  endOfWord(from: number, more = ""): number {
    let end = from;
    for (; end < this.text.length; end++) {
      this.step();
      const char = this.text[end] as string;
      if (!this.isWord(char) && !more.includes(char)) break;
    }
    return end;
  }

  run(): void {
    const { text, language } = this;
    if (this.open?.what === "until") {
      if (text.trim() === this.open.line) this.open = undefined;
      else this.take(text.length, "string");
      return;
    }
    language.begin?.(this);
    while (this.at < text.length) {
      this.step();
      const { open, at } = this;
      const char = text[at] as string;
      if (open?.what === "quote") this.#goOn(open, at);
      else if (isSpace(char)) this.at++;
      else if (open?.what === "tag") this.#inTag(open, char);
      else if (open?.what === "children") this.#between(open, char);
      else if (language.own?.(this, char)) continue;
      else if (this.#quote(char)) continue;
      else if (open?.what === "hole" && this.#inHole(open, char)) continue;
      else if (isDigit(char)) this.#number();
      else if (this.isWord(char)) this.#word();
      else {
        this.take(at + 1, undefined);
        this.wantsValue = !")]}".includes(char);
      }
    }
    // What can't go over a line has ended with it, also when its end is missing.
    while (this.open?.what === "quote" && !this.open.quote.lines)
      this.open = this.open.under;
    language.end?.(this);
  }

  // Strings and comments ------------------------------------------------------

  #quote(char: string): boolean {
    const { text, at, language } = this;
    for (const quote of language.quotes.get(char) ?? []) {
      if (!text.startsWith(quote.open, at)) continue;
      const before = text[at - 1];
      if (quote.after === "space" && before !== undefined && !isSpace(before))
        continue;
      // As in "don't".
      if (quote.after === "no word" && this.isWord(before)) continue;
      this.enter(quote);
      return true;
    }
    return false;
  }

  /** It begins here. `start` is before that when something belongs to it. */
  enter(quote: Quote, start = this.at): void {
    this.at += quote.open.length;
    const open: Open = { what: "quote", quote, depth: 0, under: this.open };
    this.open = open;
    this.#goOn(open, start);
  }

  #goOn(open: Extract<Open, { what: "quote" }>, start: number): void {
    const { text } = this;
    const { quote, under } = open;
    let { depth } = open;
    let at = this.at;
    while (at < text.length && quote.close !== undefined) {
      this.step();
      if (quote.escapes && text[at] === "\\") at += 2;
      else if (quote.hole !== undefined && text.startsWith(quote.hole, at)) {
        this.take(at, quote.kind, start);
        this.at += quote.hole.length;
        this.last = "{";
        this.wantsValue = true;
        this.open = { what: "hole", depth: 0, under: { ...open, depth } };
        return;
      } else if (quote.nests && text.startsWith(quote.open, at)) {
        at += quote.open.length;
        depth++;
      } else if (text.startsWith(quote.close, at)) {
        at += quote.close.length;
        if (depth-- > 0) continue;
        this.take(at, this.language.nameOf?.(this, at) ?? quote.kind, start);
        // After a comment comes what would have come without it.
        if (quote.kind !== "comment") this.wantsValue = false;
        this.open = under;
        return;
      } else at++;
    }
    this.take(text.length, quote.kind, start);
    this.open = depth === open.depth ? open : { ...open, depth };
  }

  /** The end of it, or of a bracket within it. */
  #inHole(open: Extract<Open, { what: "hole" }>, char: string): boolean {
    if (char !== "{" && char !== "}") return false;
    this.take(this.at + 1, undefined);
    this.wantsValue = char === "{";
    const depth = open.depth + (char === "{" ? 1 : -1);
    this.open = depth < 0 ? open.under : { ...open, depth };
    return true;
  }

  // Numbers and words ---------------------------------------------------------

  #number(): void {
    const { text, at } = this;
    let end = at + 1;
    for (; end < text.length; end++) {
      this.step();
      const char = text[end] as string;
      if (char === "." && isDigit(text[end + 1])) continue;
      // As in 1e-5, and not in 0xe-5.
      const isSign =
        (char === "+" || char === "-") &&
        /[eE]/.test(text[end - 1] as string) &&
        isDigit(text[end + 1]) &&
        !/[xX]/.test(text[at + 1] as string);
      if (!isSign && !isLetter(char) && !isDigit(char)) break;
    }
    this.take(end, "number");
    this.wantsValue = false;
  }

  #word(): void {
    const { text, at, last, language } = this;
    const end = this.endOfWord(at);
    const word = text.slice(at, end);
    const key = language.isCaseless ? word.toLowerCase() : word;
    const next = text[end];
    let kind: Kind | undefined;
    // What follows a dot is the name of something, whatever it is called.
    if (last !== ".") {
      const isKey =
        language.hasKeys && next === ":" && key !== "default" && last !== "?";
      if (language.keywords.has(key) && !isKey) kind = "keyword";
      else if (language.softly.has(key) && isFollowed(text, end))
        kind = "keyword";
      else if (language.constants.has(key) && !isKey) kind = "number";
      else if (language.types.has(key)) kind = "type";
      else if (
        language.capitals &&
        isTypeName(word) &&
        !(next === "(" && language.capitals === "or called")
      )
        kind = "type";
    }
    if (kind === undefined && next === "(" && language.calls) kind = "call";
    if (kind === undefined && language.capitals && isTypeName(word))
      kind = "type";
    this.take(end, kind);
    this.wantsValue = kind === "keyword";
  }

  // Tags ----------------------------------------------------------------------

  /** `<` is here, and it is one of a tag. */
  enterTag(): void {
    const { text, at } = this;
    const closes = text[at + 1] === "/";
    this.open = { what: "tag", closes, under: this.open };
    this.at += closes ? 2 : 1;
    this.take(this.endOfWord(this.at, ".:-"), "tag");
  }

  #inTag(open: Extract<Open, { what: "tag" }>, char: string): void {
    const { text, at, language } = this;
    if (char === ">") {
      const { closes, under } = open;
      const isWhole = text[at - 1] === "/";
      this.take(at + 1, undefined);
      if (language.hasTags !== "in code") this.open = under;
      else if (closes)
        this.open = under?.what === "children" ? under.under : under;
      else this.open = isWhole ? under : { what: "children", under };
      // After the last one comes code again.
      this.wantsValue = false;
    } else if (char === "{" && language.hasTags === "in code") {
      this.take(at + 1, undefined);
      this.wantsValue = true;
      this.open = { what: "hole", depth: 0, under: open };
    } else if (this.#quote(char)) return;
    else if (this.isWord(char)) this.take(this.endOfWord(at, ":-@."), "type");
    else this.take(at + 1, undefined);
  }

  #between(open: Extract<Open, { what: "children" }>, char: string): void {
    const { text, at, language } = this;
    const next = text[at + 1];
    if (char === "<" && text.startsWith("<!--", at) && this.#quote(char))
      return;
    if (char === "<" && (isLetter(next) || "/>!".includes(next ?? " ")))
      this.enterTag();
    else if (char === "{" && language.hasTags === "in code") {
      this.take(at + 1, undefined);
      this.wantsValue = true;
      this.open = { what: "hole", depth: 0, under: open };
    } else this.take(at + 1, undefined);
  }
}

/** "type" and "from" are names as well, unless something comes after them. */
function isFollowed(text: string, at: number): boolean {
  const next = text[at + 1];
  return (
    text[at] === " " &&
    (isLetter(next) || isDigit(next) || "\"'`{*[$".includes(next ?? "="))
  );
}

/** `Refund` and `T`, and not `MAX_REFUNDS`. */
const isTypeName = (word: string): boolean =>
  /^[A-Z]/.test(word) && (word.length === 1 || /[a-z]/.test(word));

export interface Scanned {
  spans: readonly Span[];
  open: Open | undefined;
}

const NONE: readonly Span[] = [];

/** What is in one line, without its line break, and what the next one is in. */
export function scan(
  text: string,
  language: Language,
  open: Open | undefined,
): Scanned & { steps: number } {
  if (text.length > LONGEST_LINE) return { spans: NONE, open, steps: 0 };
  const it = new Scan(text, language, open);
  try {
    it.run();
  } catch (error) {
    if (!(error instanceof TooMany)) throw error;
    return { spans: NONE, open: undefined, steps: it.steps };
  }
  return { spans: it.spans, open: it.open, steps: it.steps };
}
