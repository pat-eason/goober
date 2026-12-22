import { expect, test } from "vitest";
import { leftOver } from "./gap.ts";

/** Every letter is ten wide. */
const tens = (count: number) => count * 10;

test("a name with enough room leaves nothing over", () => {
  expect(leftOver(tens, 10, 100, 8)).toBe(0);
  expect(leftOver(tens, 0, 0, 8)).toBe(0);
});

test("what is left is behind the last letter that fits with the dots", () => {
  // Nine letters and the dots are 98 wide.
  expect(leftOver(tens, 20, 98, 8)).toBe(0);
  expect(leftOver(tens, 20, 99, 8)).toBe(1);
  expect(leftOver(tens, 20, 107, 8)).toBe(9);
  expect(leftOver(tens, 20, 108, 8)).toBe(0);
  // Less than a letter too many cuts as well.
  expect(leftOver(tens, 10, 99.5, 8)).toBeCloseTo(1.5);
});

test("without room for a letter nothing moves", () => {
  expect(leftOver(tens, 20, 12, 8)).toBe(0);
  expect(leftOver(tens, 20, 4, 8)).toBe(0);
});
