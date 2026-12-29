import { expect, test } from "vitest";
import { folded, placesOf } from "./text.ts";

test("find_text: whichever letters are capitals, and none inside of another", () => {
  expect(placesOf("Redis, redis and REDIS", "redis")).toEqual([0, 7, 17]);
  expect(placesOf("Redis, redis and REDIS", "REDIS")).toEqual([0, 7, 17]);
  expect(placesOf("aaaa", "aa")).toEqual([0, 2]);
  expect(placesOf("nothing", "redis")).toEqual([]);
  expect(placesOf("nothing", "")).toEqual([]);
  // What means something in a pattern is only itself.
  expect(placesOf("a.b a*b (x)", "a.b")).toEqual([0]);
  expect(placesOf("a.b a*b (x)", "(x)")).toEqual([8]);
});

test("find_text: a letter that gets longer moves nothing", () => {
  const text = "\u0130stanbul, Redis";
  expect(text.toLowerCase()).not.toHaveLength(text.length);
  expect(folded(text)).toHaveLength(text.length);
  expect(placesOf(text, "redis")).toEqual([text.indexOf("Redis")]);
  expect(placesOf("\u{1f600} Redis", "redis")).toEqual([3]);
});
