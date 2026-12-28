import { expect, test } from "vitest";
import { piecesOf } from "./found.ts";
import { Markdown } from "./markdown.ts";

const pieces = (text: string) =>
  piecesOf(new Markdown().append(text).end().blocks);

test("find_in_talk: a text in pieces, as it is drawn", () => {
  expect(
    pieces(
      [
        "## Where the **limit** belongs",
        "Use `redis` and *not* the ~~old~~ table.",
        "- first",
        "- second\n  - inside of it",
        "> somebody said this",
        "```ts\nconst a = 1;\nconst b = 2;\n```",
        "| Place | Cost |\n|---|---|\n| Gateway | 0.4 ms |",
      ].join("\n\n"),
    ),
  ).toEqual([
    "Where the limit belongs",
    "Use redis and not the old table.",
    "first",
    "second",
    "inside of it",
    "somebody said this",
    "const a = 1;\nconst b = 2;\n",
    ...["Place", "Cost", "Gateway", "0.4 ms"],
  ]);
});

test("find_in_talk: the address of a link, and characters that nobody can see", () => {
  expect(pieces("See [the RFC](https://example.com/a).")).toEqual([
    "See the RFC https://example.com/a.",
  ]);
  expect(pieces("See https://example.com/a now")).toEqual([
    "See https://example.com/a now",
  ]);
  expect(pieces("a\u202eb")).toEqual(["aU+202Eb"]);
});
