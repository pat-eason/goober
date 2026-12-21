// How well two colours can be told apart, as WCAG 2 measures it, and colours
// made from others. All of them are `#rrggbb`. The engine checks a palette of
// the user's own with the same formula, see services/settings/palette.rs.

/** For everything that has to be read. */
export const TEXT = 4.5;
/** For lines and dots. */
export const SHAPE = 3;

const parts = (color: string): number[] =>
  [1, 3, 5].map((at) => Number.parseInt(color.slice(at, at + 2), 16));

/** Each part of a colour as an amount of light, from 0 to 1. */
const light = (color: string): number[] =>
  parts(color).map((part) => {
    const value = part / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });

export function luminance(color: string): number {
  const [r = 0, g = 0, b = 0] = light(color);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** From 1, the same, to 21, black and white. */
export function contrast(one: string, other: string): number {
  const [a, b] = [luminance(one), luminance(other)];
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}

/** So much of `other` in `one`, from 0 to 1. */
export function mix(one: string, other: string, share: number): string {
  const more = parts(other);
  const mixed = parts(one).map((part, at) =>
    Math.round(part * (1 - share) + (more[at] ?? 0) * share)
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${mixed.join("")}`;
}

/**
 * `color`, with no more of `ink` in it than it takes to stand out from all of
 * the `grounds`. When nothing helps it is `ink`.
 */
export function legible(
  color: string,
  grounds: readonly string[],
  needed: number,
  ink: string,
): string {
  for (let share = 0; share < 1; share += 0.05) {
    const mixed = mix(color, ink, share);
    if (grounds.every((ground) => contrast(mixed, ground) >= needed))
      return mixed;
  }
  return ink;
}

/**
 * How different two colours look, in OKLab: 0 is the same, and 1 is as far as
 * black is from white. Unlike `contrast` it knows about hues.
 */
export function difference(one: string, other: string): number {
  const [a, b] = [oklab(one), oklab(other)];
  return Math.hypot(...a.map((part, at) => part - (b[at] ?? 0)));
}

function oklab(color: string): number[] {
  const [r = 0, g = 0, b = 0] = light(color);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}
