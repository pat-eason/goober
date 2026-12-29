// What a text says once it is drawn, for whoever looks for something in it: without
// marks, and with the address behind each link. In pieces, because nothing that is
// looked for goes on from one paragraph into the next.

import { parts } from "../../shell/hidden.ts";
import { type Inline, type Link, textOf } from "./inline.ts";
import type { Block } from "./markdown.ts";

export const piecesOf = (blocks: readonly Block[]): string[] =>
  blocks.flatMap(inBlock);

function inBlock(block: Block): string[] {
  switch (block.kind) {
    case "paragraph":
    case "heading":
      return [lineOf(block.inside)];
    case "rule":
      return [];
    case "code":
      return [block.pieces.map(plain).join("")];
    case "quote":
      return piecesOf(block.inside);
    case "list":
      return block.items.flatMap(({ inside }) => piecesOf(inside));
    case "table":
      return [block.head, ...block.rows].flatMap((row) => row.map(lineOf));
  }
}

/** With the names of characters that nobody can see. */
const plain = (text: string): string =>
  parts(text)
    .map((part) => (typeof part === "string" ? part : part.hidden))
    .join("");

const lineOf = (inside: readonly Inline[]): string =>
  inside.map(pieceOf).join("");

function pieceOf(each: Inline): string {
  if (typeof each === "string") return plain(each);
  switch (each.kind) {
    case "break":
      return "";
    case "code":
      return plain(each.text);
    case "mention":
      return `@${each.name}`;
    case "link":
    case "picture":
      return linkOf(each);
    default:
      return lineOf(each.inside);
  }
}

/** As `LinkView` in text.tsx draws it. */
function linkOf({ kind, address, href, inside }: Link): string {
  const isSame = inside.length === 0 || textOf(inside) === href;
  const words = isSame ? "" : lineOf(inside);
  const picture = kind === "picture" ? "Picture, not loaded: " : "";
  if (href !== undefined) return picture + (words && `${words} `) + href;
  return `${picture}${words} ${words ? `(${plain(address)})` : plain(address)}`;
}
