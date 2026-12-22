import { expect, test } from "vitest";
import { mentions, outsiders, stillToAnswer } from "./mentions.ts";

const members = ["a", "b", "kim", "plan-2"].map((handle) => ({
  id: `id-${handle}`,
  handle,
}));
const handles = (found: readonly { handle: string }[]) =>
  found.map(({ handle }) => handle);

// The cases of the engine's own test, in crates/goober-chat/src/mentions.rs.
test("who is mentioned is who the engine asks", () => {
  for (const [text, expected] of [
    ["@a @b", ["a", "b"]],
    ["@b then @a, then @b again", ["b", "a"]],
    ["@A and @KIM", ["a", "kim"]],
    ["@nobody @b", ["b"]],
    ["@kimberly", []],
    ["no mention at all", []],
    ['(@a), "@b": @kim\'s. @plan-2-', ["a", "b", "kim", "plan-2"]],
    ["Ask @kim.", ["kim"]],
    ["**@a** > @b", ["a", "b"]],
    ["mail pat@a, see @a/b and @b.example.com or \\@kim", []],
    ["@k\u{ef}m @a\u{e9}", []],
    ["```\n@a\n```\n@b", ["b"]],
    ["```rust\n@a\n@b", []],
    ["~~~\n@a\n```\n@a\n~~~~\n@b", ["b"]],
    ["````\n```\n@a\n```\n````\n@b", ["b"]],
    ["- item\n\n      ```\n      @a\n      ```\n  @b", ["b"]],
    ["> ```\n> @a\n> ```\n> @b", ["b"]],
    ["```\r\n@a\r\n```\r\n@b", ["b"]],
    ["use `@a` and ``@b ` @b`` but @kim", ["kim"]],
    ["one ` tick and @a", ["a"]],
    ["```not a fence``` @a", ["a"]],
    ["open ` here\n\n@a ` there", ["a"]],
    ["\u{1f600}@a \u{1d400}@b", ["a"]],
    ["@", []],
    ["@a@b", []],
  ] as const)
    expect(handles(mentions(text, members)), text).toEqual(expected);
});

test("a text of nothing but marks is read in one go", () => {
  // A test that never ends is the one that fails.
  for (const each of ["` ", "@", "`` ` ", "@a ", "```\n"])
    mentions(each.repeat(200_000), members);
});

test("who is mentioned and isn't here", () => {
  const others = ["finch", "ki", "otis"].map((handle) => ({
    id: `id-${handle}`,
    handle,
  }));
  for (const [text, expected] of [
    ["@finch", ["finch"]],
    ["@Otis, @a and @finch.", ["otis", "finch"]],
    ["@fin", []],
    ["`@finch` and me@finch", []],
    // It can still become @kim, who is here.
    ["Ask @ki", []],
    ["Ask @ki ", ["ki"]],
    ["@finch and @ki", ["finch"]],
  ] as const)
    expect(handles(outsiders(text, members, others)), text).toEqual(expected);
});

test("who is still to answer", () => {
  const [lead] = members;
  const next = (
    text: string,
    ...replies: [agent: string, text: string | null][]
  ) =>
    handles(
      stillToAnswer(
        text,
        members,
        lead,
        replies.map(([agent, text]) => ({ agent: `id-${agent}`, text })),
      ),
    );
  expect(next("hello")).toEqual(["a"]);
  expect(next("@b @kim")).toEqual(["b", "kim"]);
  // The one who writes now is not waiting any more.
  expect(next("@b @kim", ["b", null])).toEqual(["kim"]);
  // Whoever is asked by an agent comes after those who wait already.
  expect(next("@a @b", ["a", "@kim and @b?"])).toEqual(["b", "kim"]);
  expect(next("@a", ["a", "I ask @a myself"])).toEqual([]);
  // Two replies each, and four that agents have asked for.
  const back: [string, string][] = [
    ["a", "@b"],
    ["b", "@a"],
    ["a", "@b"],
    ["b", "@a"],
  ];
  expect(next("@a", ...back.slice(0, 3))).toEqual(["b"]);
  expect(next("@a", ...back)).toEqual([]);
  expect(handles(stillToAnswer("hello", members, undefined))).toEqual([]);
});
