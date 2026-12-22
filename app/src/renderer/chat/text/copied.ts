// What somebody takes along who copies a message or some code from it.
//
// It is made from what is drawn and not from what was sent, so nobody takes along
// what they have not seen. What stands behind the name of a language and the title
// of a link are nowhere in the app, and can be meant for the program into which
// the text goes. Characters that nobody can see are named, as they are here.
//
// It is Markdown again, because a list should stay one where it goes. Code is only
// itself. No text ends with a line break: in a terminal that would run the last
// line before anybody has read it there.

import { unhidden } from "../../shell/hidden.ts";
import type { Inline, Link } from "./inline.ts";
import type { Block, Cell } from "./markdown.ts";

export interface Copied {
  text: string;
  /** Whether hidden characters are in it, each as its name. */
  named: boolean;
}

/** What each piece of text goes through. */
type Say = (text: string) => string;

function copied(write: (say: Say) => string): Copied {
  let named = false;
  const text = write((text) => {
    const said = unhidden(text);
    if (said !== text) named = true;
    return said;
  });
  return { text: text.trimEnd(), named };
}

/** All of a text. */
export const copiedText = (blocks: readonly Block[]): Copied =>
  copied((say) => blocksIn(blocks, say));

/** What is shown as it was written, without anything in it that is a mark. */
export const copiedPlain = (text: string): Copied => copied((say) => say(text));

export type Code = Extract<Block, { kind: "code" }>;

export const copiedCode = (code: Code): Copied =>
  copied((say) => codeIn(code, say));

const codeIn = ({ pieces }: Code, say: Say): string =>
  pieces.map(say).join("").trimEnd();

const blocksIn = (blocks: readonly Block[], say: Say): string =>
  blocks.map((block) => blockIn(block, say)).join("\n\n");

function blockIn(block: Block, say: Say): string {
  switch (block.kind) {
    case "paragraph":
      return lineIn(block.inside, say);
    case "heading":
      return `${"#".repeat(block.level)} ${lineIn(block.inside, say)}`;
    case "rule":
      return "---";
    case "code": {
      const code = codeIn(block, say);
      const fence = "`".repeat(Math.max(3, longestRun(code) + 1));
      return `${fence}${say(block.language)}\n${code}\n${fence}`;
    }
    case "quote":
      return blocksIn(block.inside, say).replace(/^(?=(.?))/gm, (_, next) =>
        next === "" ? ">" : "> ",
      );
    case "list":
      return block.items
        .map(({ ticked, inside }, at) => {
          const { start } = block;
          const mark = start === undefined ? "- " : `${start + at}. `;
          const box = ticked === undefined ? "" : ticked ? "[x] " : "[ ] ";
          const text = `${box}${entryIn(inside, say)}`;
          // What belongs to it is set in as far as its text.
          const setIn = `\n${" ".repeat(mark.length)}`;
          return mark + text.replace(/\n(?=.)/g, setIn);
        })
        .join("\n");
    case "table":
      return tableIn(block, say);
  }
}

/** A list right below its line, as somebody writes one, and the rest apart. */
const entryIn = (blocks: readonly Block[], say: Say): string =>
  blocks
    .map((block, at) => {
      const apart = at === 0 ? "" : block.kind === "list" ? "\n" : "\n\n";
      return apart + blockIn(block, say);
    })
    .join("");

const LINES = { start: ":--", center: ":-:", end: "--:" };

function tableIn(
  { align, head, rows }: Extract<Block, { kind: "table" }>,
  say: Say,
): string {
  const row = (cells: readonly string[]) => `| ${cells.join(" | ")} |`;
  const words = (cell: Cell) => lineIn(cell, say).replaceAll("|", "\\|");
  return [
    row(head.map(words)),
    row(head.map((_, at) => LINES[align[at] ?? "start"])),
    ...rows.map((cells) => row(cells.map(words))),
  ].join("\n");
}

const lineIn = (inside: readonly Inline[], say: Say): string =>
  inside.map((each) => pieceIn(each, say)).join("");

function pieceIn(each: Inline, say: Say): string {
  if (typeof each === "string") return say(each);
  switch (each.kind) {
    case "break":
      return "\n";
    case "code": {
      const text = say(each.text);
      const marks = "`".repeat(longestRun(text) + 1);
      const room = /^`|`$/.test(text) ? " " : "";
      return `${marks}${room}${text}${room}${marks}`;
    }
    case "mention":
      return `@${each.name}`;
    case "link":
    case "picture":
      return linkIn(each, say);
    case "strong":
      return `**${lineIn(each.inside, say)}**`;
    case "em":
      return `*${lineIn(each.inside, say)}*`;
    case "del":
      return `~~${lineIn(each.inside, say)}~~`;
  }
}

function linkIn({ kind, address, href, inside }: Link, say: Say): string {
  const words = lineIn(inside, say);
  const to = say(href ?? address);
  if (kind === "link" && (words === "" || words === to)) return to;
  const place = /[\s()<>]/.test(to) ? `<${to}>` : to;
  return `${kind === "picture" ? "!" : ""}[${words}](${place})`;
}

/** The most backticks in a row. */
function longestRun(text: string): number {
  let longest = 0;
  for (const [run] of text.matchAll(/`+/g))
    longest = Math.max(longest, run.length);
  return longest;
}
