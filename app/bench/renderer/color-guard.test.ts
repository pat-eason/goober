import { expect, test } from "vitest";
import { ColorGuard, LIMIT, WINDOW_MS } from "./color-guard.ts";

const encode = (text: string) => new TextEncoder().encode(text);
const decode = (bytes: Uint8Array) => Buffer.from(bytes).toString("latin1");

/** The `i`th of many different colours. */
const color = (i: number) => `${(i * 7) % 256};${(i >> 3) % 256};${i % 256}`;
const words = (from: number, count: number) =>
  Array.from({ length: count }, (_, i) => `\x1b[38;2;${color(from + i)}mword `);

/** A guard that has seen too many colours just now. */
function activeGuard(): ColorGuard {
  const guard = new ColorGuard();
  guard.filter(encode(`${words(0, LIMIT + 2).join("")}\x1b[0m`), 0);
  expect(guard.active).toBe(true);
  return guard;
}

/** What comes out of `guard` for `text`, in chunks of `size` bytes. */
function pass(guard: ColorGuard, text: string | Uint8Array, size = 1e9) {
  const bytes = typeof text === "string" ? encode(text) : text;
  let out = "";
  for (let at = 0; at < bytes.length; at += size)
    out += decode(guard.filter(bytes.slice(at, at + size), 1));
  return out + decode(guard.flush());
}

const latin1 = (text: string) => decode(encode(text));

test("output within the limit is the very same object", () => {
  const guard = new ColorGuard();
  for (let time = 0; time < 5 * WINDOW_MS; time += 100) {
    const chunk = encode(words(0, 512).join(""));
    const before = decode(chunk);
    expect(guard.filter(chunk, time)).toBe(chunk);
    expect(decode(chunk)).toBe(before);
  }
  expect(guard.activations).toBe(0);
  expect(guard.mostStyles).toBe(512);
});

test("exactly the limit is allowed and one more is not", () => {
  const guard = new ColorGuard();
  guard.filter(encode(words(0, LIMIT).join("")), 0);
  expect(guard.active).toBe(false);
  guard.filter(encode(words(LIMIT, 1).join("")), 1);
  expect(guard.active).toBe(true);
  expect(guard.activations).toBe(1);
});

test("colours that nothing is printed in do not count", () => {
  const guard = new ColorGuard();
  const unused = Array.from(
    { length: 5000 },
    (_, i) => `\x1b[38;2;${color(i)}m`,
  );
  guard.filter(encode(unused.join("")), 0);
  expect(guard.mostStyles).toBe(0);
});

test("colours are rounded to 512, and nothing else changes", () => {
  const text = words(5000, 3000).join("");
  const out = pass(activeGuard(), text);
  expect(out).toHaveLength(text.length);
  const colors = /\[38;2;([\d;]+)m/g;
  expect(out.replace(colors, "") === text.replace(colors, "")).toBe(true);
  const used = new Set(
    [...out.matchAll(colors)].map((match) =>
      (match[1] as string).split(";").map(Number).join(";"),
    ),
  );
  expect(used.size).toBeLessThanOrEqual(512);
  for (const part of [...used].join(";").split(";"))
    expect([0, 32, 64, 96, 128, 160, 192, 255]).toContain(Number(part));
});

test.each([
  ["text", "\x1b[38;2;255;100;9mx", "\x1b[38;2;255;096;0mx"],
  ["background", "\x1b[48;2;40;41;42mx", "\x1b[48;2;32;32;32mx"],
  ["underline", "\x1b[58;2;200;1;65mx", "\x1b[58;2;192;0;64mx"],
  [
    "all in one, between other attributes",
    "\x1b[1;38;2;40;40;40;4;48;2;70;70;70;58;2;99;99;99;31mx",
    "\x1b[1;38;2;32;32;32;4;48;2;64;64;64;58;2;96;96;96;31mx",
  ],
  ["colons", "\x1b[38:2:40:41:42mx", "\x1b[38:2:32:32:32mx"],
  ["a colour space", "\x1b[38:2::40:41:42mx", "\x1b[38:2::32:32:32mx"],
  ["both separators", "\x1b[38;2:0:40:41:42mx", "\x1b[38;2:0:32:32:32mx"],
  [
    "an underline style with a colon",
    "\x1b[4:3;58:2::40:41:42mx",
    "\x1b[4:3;58:2::32:32:32mx",
  ],
  ["the one-character start", "\u009b38;2;40;41;42mx", "\u009b38;2;32;32;32mx"],
  ["zeros in front", "\x1b[38;2;0040;041;42mx", "\x1b[38;2;0032;032;32mx"],
  ["too large a number", "\x1b[38;2;300;0;0mx", "\x1b[38;2;032;0;0mx"],
  ["too few numbers", "\x1b[38;2;40mx", "\x1b[38;2;32mx"],
  ["empty numbers", "\x1b[38;2;;;42mx", "\x1b[38;2;;;32mx"],
  ["a newline inside", "\x1b[38;2;4\n0;41;42mx", "\x1b[38;2;3\n2;32;32mx"],
])("%s, however it is cut up", (_, text, expected) => {
  for (let size = 1; size <= text.length + 1; size++) {
    // A control character cannot wait, so then the colour stays as it was.
    if (text.includes("\n") && size <= text.length) continue;
    expect(pass(activeGuard(), text, size)).toBe(latin1(expected));
  }
});

test.each([
  ["a palette colour", "\x1b[38;5;99mx\x1b[48:5:100mx"],
  ["plain attributes", "\x1b[40;41;42;99;100mx"],
  ["a mode nobody knows", "\x1b[38;9;40;41;42;43mx"],
  ["another final character", "\x1b[38;2;40;41;42Hx"],
  ["a private sequence", "\x1b[?38;2;40;41;42mx"],
  ["a sequence that is broken off", "\x1b[38;2;40\x1841;42mx"],
  ["a title", "\x1b]0;38;2;40;41;42m\x07x"],
  ["text without a sequence", "38;2;40;41;42m 漢字 © é"],
  ["no end", "\x1b[38;2;40;41"],
  ["no end and far too long", `\x1b[38;2;${"1".repeat(5000)}`],
])("%s stays as it is", (_, text) => {
  for (const size of [1, 2, 3, 7, 1e9])
    expect(pass(activeGuard(), text, size)).toBe(latin1(text));
});

test("a sequence that was partly passed on keeps its colour", () => {
  const guard = new ColorGuard();
  const last = "\x1b[38;2;200;201;202mword";
  const text = words(0, LIMIT + 1).join("") + last;
  const cut = text.length - 12;
  const first = guard.filter(encode(text.slice(0, cut)), 0);
  expect(guard.active).toBe(true);
  const second = guard.filter(encode(text.slice(cut)), 1);
  expect(decode(first) + decode(second) === text).toBe(true);
  expect(pass(guard, last)).toBe("\x1b[38;2;192;192;192mword");
});

test("control characters in an unfinished sequence are not held back", () => {
  const guard = activeGuard();
  const start = "\x1b[38;2;40\r\n";
  expect(decode(guard.filter(encode(start), 1))).toBe(start);
});

test("it ends when the colours do, and starts again when they do", () => {
  const guard = activeGuard();
  const calm = words(7, 100).join("");
  // The first window still counts the colours from before.
  expect(pass(guard, calm)).not.toBe(calm);
  for (let window = 1; window <= 2; window++)
    guard.filter(encode(calm), window * WINDOW_MS);
  expect(guard.active).toBe(false);
  expect(decode(guard.filter(encode(calm), 2 * WINDOW_MS + 1))).toBe(calm);
  guard.filter(encode(words(0, LIMIT + 2).join("")), 2 * WINDOW_MS + 2);
  expect(guard.activations).toBe(2);
});

test("a pause is enough to end it", () => {
  const guard = activeGuard();
  guard.filter(encode("later"), 3 * WINDOW_MS);
  expect(guard.active).toBe(false);
});

test("pairs of colours are rounded further until there are few enough", () => {
  const guard = activeGuard();
  const pairs = Array.from(
    { length: 30_000 },
    (_, i) => `\x1b[38;2;${color(i)};48;2;${i % 251};${(i >> 5) % 256};0mx`,
  );
  // As numbers, because 0 and 000 are the same colour.
  const sequences = (text: string) =>
    new Set(
      text
        .split("\x1b")
        .slice(20_000)
        .map((part) => String(part.match(/\d+/g)?.map(Number))),
    );
  expect(sequences(pairs.join("")).size).toBeGreaterThan(9000);
  const out = sequences(pass(guard, pairs.join("")));
  expect(out.size).toBeLessThanOrEqual(LIMIT);
});

test("nonsense never changes more than digits, and never gets lost", () => {
  // Pieces that mean something to a terminal, in every wrong order.
  const pieces = [
    ..."\x1b[\x1b[38;2;48:2:58;5;m;:0129?>$ \x9b\xc2\x18\x7f\n\x07xyH",
    "\x1b[38;2;",
    "\x1b[48:2::",
    "255",
    "99999999999",
  ].map((piece) => Buffer.from(piece, "latin1"));
  let seed = 1;
  const next = (n: number) => {
    seed = (Math.imul(seed, 1103515245) + 12345) & 0x7fffffff;
    return (seed >> 8) % n;
  };
  for (let round = 0; round < 2000; round++) {
    const bytes = new Uint8Array(
      Buffer.concat(
        Array.from({ length: 40 }, () => pieces[next(pieces.length)] as Buffer),
      ),
    );
    const before = decode(bytes);
    const calm = new ColorGuard();
    expect(pass(calm, bytes.slice(), 1 + next(50))).toBe(before);
    const out = pass(activeGuard(), bytes.slice(), 1 + next(50));
    expect(out.replace(/\d/g, "0")).toBe(before.replace(/\d/g, "0"));
  }
});
