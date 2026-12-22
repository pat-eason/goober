import { expect, test } from "vitest";
import { Look, TO_PRESS_MS, TO_READ_MS } from "./look.ts";

const HERE = { x: 40, y: 200 };

function looking() {
  let now = 5_000;
  const look = new Look(() => now);
  const wait = (ms: number) => {
    now += ms;
  };
  return { look, wait };
}

test("nothing counts before it was seen for long enough", () => {
  const { look, wait } = looking();
  expect(look.lasted(0, HERE)).toBe(false);
  look.begins(HERE);
  wait(TO_PRESS_MS - 1);
  expect(look.lasted(TO_PRESS_MS, HERE)).toBe(false);
  wait(1);
  expect(look.lasted(TO_PRESS_MS, HERE)).toBe(true);
});

test("a number takes a longer look than a click", () => {
  const { look, wait } = looking();
  look.begins(HERE);
  wait(TO_PRESS_MS);
  expect(look.lasted(TO_READ_MS, HERE)).toBe(false);
  wait(TO_READ_MS - TO_PRESS_MS);
  expect(look.lasted(TO_READ_MS, HERE)).toBe(true);
});

test("the time begins anew when it went out of view", () => {
  const { look, wait } = looking();
  look.begins(HERE);
  wait(TO_READ_MS);
  look.ends();
  expect(look.lasted(TO_PRESS_MS, HERE)).toBe(false);
  look.begins(HERE);
  expect(look.lasted(TO_PRESS_MS, HERE)).toBe(false);
});

test("what has moved was not seen where it is now", () => {
  const { look, wait } = looking();
  look.begins(HERE);
  wait(TO_READ_MS);
  expect(look.lasted(TO_PRESS_MS, { x: 40, y: 240 })).toBe(false);
  expect(look.lasted(TO_PRESS_MS, { x: 41, y: 200 })).toBe(false);
  // Rounding is no move.
  expect(look.lasted(TO_PRESS_MS, { x: 40.4, y: 199.6 })).toBe(true);
});
