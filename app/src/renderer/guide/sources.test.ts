// What must stay out of the page that explains Goober, read from the code itself. It
// is there to be read: it asks for nothing, changes nothing, and nothing on it goes on
// by itself for longer than a picture.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const RENDERER = join(import.meta.dirname, "..");

/** Comments can name what the code must not do. */
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
const sources = new Map(
  readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.(tsx?|css)$/.test(path))
    .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
    .sort()
    .map((path) => [path, codeOf(readFileSync(join(RENDERER, path), "utf8"))]),
);
const own = [...sources].filter(([path]) => path.startsWith("guide/"));
const code = own.filter(([path]) => !path.endsWith(".css"));
const drawings = code.filter(
  ([path]) =>
    path.startsWith("guide/pictures/") && !/\/(play|picture)\.tsx?$/.test(path),
);
const using = (what: RegExp, files = code) =>
  files.filter(([, source]) => what.test(source)).map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(code.length).toBeGreaterThan(10);
  expect(drawings.length).toBeGreaterThan(5);
  expect(own.map(([path]) => path)).toContain("guide/guide.css");
});

test("the page calls nothing of the engine, and hears nothing from it", () => {
  expect(using(/\bcall\(|\binvoke\b|\bsubscribe\b|shell\/engine/)).toEqual([]);
  expect(using(/\bfetch\(|XMLHttpRequest|WebSocket|\bimport\(/)).toEqual([]);
  // The menu of the app says that somebody has chosen the page, and that is all.
  const asked = code.flatMap(([, it]) => it.match(/\bgoober\.\w+/g) ?? []);
  expect(asked).toEqual(["goober.onMenu"]);
  // The data of a screen is in a folder with that name, or it is made there.
  const from = code.flatMap(([, it]) => it.match(/ from "[^"]+"/g) ?? []);
  expect(from.length).toBeGreaterThan(20);
  expect(from.filter((it) => /\/data(\/|\.ts)/.test(it))).toEqual([]);
});

test("it keeps one word: that somebody was here", () => {
  const kept = code.flatMap(([, it]) => it.match(/\w+Storage\.\w+\(.*/g) ?? []);
  expect(kept).toEqual([
    "localStorage.getItem(WAS_HERE) !== null;",
    'localStorage.setItem(WAS_HERE, "yes");',
  ]);
});

test("a picture is only drawn: nothing in it can be pressed, moved to or dropped on", () => {
  expect(
    using(
      /\bon[A-Z]\w+=|\bhref=|\btabIndex\b|<(a|button|input|textarea)\b|\brole=/,
      drawings,
    ),
  ).toEqual([]);
  expect(using(/\b(drag|drop)\w*/i)).toEqual([]);
  // Around each of them, wherever one is shown.
  for (const [path, source] of code)
    for (const [stage] of source.matchAll(
      /<div className="picture-stage"[^>]*/g,
    ))
      expect(stage, path).toMatch(/ inert aria-hidden="true"$/);
  expect(using(/className="picture-stage"/)).toEqual([
    "guide/guide.tsx",
    "guide/pictures/picture.tsx",
  ]);
});

test("time goes on in one place, and it ends there", () => {
  expect(
    using(/\bset(Timeout|Interval)\(|\brequestAnimationFrame\(|\.animate\(/),
  ).toEqual(["guide/pictures/play.ts"]);
  expect(using(/\bsetInterval\(|\brequestAnimationFrame\(/)).toEqual([]);
  // Nothing in a picture has a time of its own that could be longer than its step.
  const styles = own.filter(([path]) => path.endsWith(".css"));
  expect(styles.length).toBe(2);
  for (const [path, style] of styles) {
    expect(style, path).not.toMatch(/\binfinite\b|@keyframes|\banimation\b/);
    for (const [, all] of style.matchAll(/transition:([^;]+);/g))
      for (const one of (all as string).split(/,(?![^(]*\))/))
        expect(one.trim(), path).toMatch(
          /^(opacity|translate|clip-path|background-color|border-color) var\(--time-(hover|enter|leave|arrive)\) var\(--ease-(respond|arrive)\)( var\(--time-\w+\))?$/,
        );
  }
});
