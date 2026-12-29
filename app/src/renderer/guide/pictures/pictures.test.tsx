// What is drawn, step by step, without a window. Whether it moves is in play.test.ts,
// and how it looks and sounds in e2e/guide.spec.ts.

import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";

const location = { hash: "" };
vi.stubGlobal("location", location);
vi.stubGlobal("localStorage", { getItem: () => null, setItem() {} });
vi.stubGlobal("document", { querySelector: () => null, addEventListener() {} });
const invoke = vi.fn();
const subscribe = vi.fn();
vi.stubGlobal("window", {
  location,
  addEventListener() {},
  goober: {
    onStatus() {},
    onMenu() {},
    invoke,
    subscribe,
    lastLook: () => null,
  },
});

const { CHAPTERS } = await import("../chapters.ts");
const { LONGEST, secondsOf } = await import("./play.ts");

const pictures = CHAPTERS.flatMap((chapter) =>
  "picture" in chapter ? [chapter.picture] : [],
);
const stills = CHAPTERS.flatMap((chapter) =>
  "still" in chapter ? [chapter.still] : [],
);

const drawn = ({ Draw }: (typeof pictures)[number], at?: number) =>
  renderToStaticMarkup(<Draw at={at} />);
/** Its elements in their order, without how they are at a step. */
const bones = (html: string) => html.match(/<[a-z]+/g);
const words = (html: string) => html.replaceAll(/<[^>]+>/g, " ");

test("pictures_drawn: none of them takes longer than eight seconds", () => {
  expect(pictures).toHaveLength(5);
  for (const { steps } of pictures) {
    expect(secondsOf(steps) * 1000).toBeLessThanOrEqual(LONGEST);
    // The button says it, and nobody counts in tenths.
    expect(Number.isInteger(secondsOf(steps))).toBe(true);
    // A line has to be there for as long as it takes to notice and to read it.
    for (const { says, lasts } of steps)
      expect(lasts, says).toBeGreaterThanOrEqual(
        200 + 200 * says.split(" ").length,
      );
  }
});

describe.each(pictures.map((picture) => [picture.says, picture] as const))(
  "%s",
  (_, picture) => {
    const { says, steps } = picture;
    const all = [undefined, ...steps.keys()];

    test("pictures_drawn: every step shows something else", () => {
      const seen = steps.map((_, at) => drawn(picture, at));
      expect(new Set(seen).size).toBe(steps.length);
      expect(new Set([says, ...steps.map((step) => step.says)]).size).toBe(
        steps.length + 1,
      );
    });

    test("pictures_drawn: everything has its room from the beginning, so nothing jumps", () => {
      const still = bones(drawn(picture));
      for (const at of all) expect(bones(drawn(picture, at))).toEqual(still);
    });

    test("pictures_still: all of it is there and nothing has stepped back", () => {
      const still = drawn(picture);
      expect(still).not.toMatch(/data-is="(before|past|now)"/);
      for (const at of steps.keys())
        expect(words(still), `step ${at}`).toBe(words(drawn(picture, at)));
    });

    test("pictures_drawn: at the last step everything has come", () => {
      expect(drawn(picture, steps.length - 1)).not.toContain(
        'data-is="before"',
      );
    });
  },
);

test("nothing in a picture can be pressed, focused or found by a name", () => {
  const everything = [
    ...pictures.flatMap((picture) =>
      [undefined, ...picture.steps.keys()].map((at) => drawn(picture, at)),
    ),
    ...stills.map((Still) => renderToStaticMarkup(<Still />)),
  ];
  expect(everything.length).toBeGreaterThan(30);
  for (const html of everything) {
    expect(html).not.toMatch(
      /<(a|button|input|select|textarea|summary|video|audio|iframe|img)\b/,
    );
    expect(html).not.toMatch(
      /\s(href|tabindex|contenteditable|draggable|role|id|aria-live)=/i,
    );
    // The real ones are found by these: by keys, by menus and by what is dropped.
    expect(html).not.toMatch(/\sdata-(message|slash|drop|tab|row|session)\b/);
  }
  expect(invoke).not.toHaveBeenCalled();
  expect(subscribe).not.toHaveBeenCalled();
});
