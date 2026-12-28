// A whole palette from nine colours. Four of the palettes are made this way:
// three from colours that were chosen here, and the user's own from what the
// engine makes of two.

import type { PaletteColors } from "@goober/protocol";
import { charcoal } from "../../shell/tokens/charcoal.ts";
import type { ColorToken, Palette } from "../../shell/tokens/palette.ts";
import { contrast, legible, luminance, mix, SHAPE, TEXT } from "./contrast.ts";
import { paper } from "./paper.ts";

/** Tokens that text can have, besides those that are given. */
const WRITTEN = ["added", "removed", "error"] as const;
/** The same for text on the ground of a terminal, and in a change to a file. */
const PRINTED = [
  "code-plain",
  "code-keyword",
  "code-string",
  "code-type",
  "code-tag",
  "code-call",
  "code-number",
  "code-comment",
] as const;
const IDENTITIES = [
  "identity-rose",
  "identity-lilac",
  "identity-periwinkle",
  "identity-sky",
  "identity-mint",
  "identity-sage",
  "identity-sand",
  "identity-grey",
] as const;

/**
 * What is not given comes from the standard palette, or from the light one when
 * the ink is dark. Where that could not be read on these grounds it gets some of
 * the ink, and no more of it than it takes. So everything can be read as long as
 * the engine finds nothing wrong with the nine.
 */
export function fill(
  { name, leastContrast }: Pick<Palette, "name" | "leastContrast">,
  given: PaletteColors,
): Palette {
  const { ground, panel, card, edge, ink, ink_soft, track, waiting } = given;
  const like = luminance(ink) > luminance(panel) ? charcoal : paper;
  // The engine does not look at what is written on something selected. So where
  // the softer text could not be read there, it stands out less.
  const raised =
    under(ink_soft, (less) => mix(given.raised, card, less)) ?? card;
  // Links and the softer text are on it too, and the engine knows nothing of it.
  const own =
    under(ink_soft, (less) => mix(card, track, 0.2 * (1 - less))) ?? card;
  const grounds = [ground, panel, card, raised, own];
  const more = (share: number) => mix(panel, ink, share);
  const lines = {
    "added-line": mix(ground, like.colors.added, 0.14),
    "removed-line": mix(ground, like.colors.removed, 0.14),
  };
  const word = (of: "added" | "removed") => {
    const line = lines[`${of}-line`];
    return (
      under(ink, (less) => mix(line, like.colors[of], 0.2 * (1 - less))) ?? line
    );
  };
  const words = {
    "added-word": word("added"),
    "removed-word": word("removed"),
  };
  const printedOn = [ground, ...Object.values(lines)];
  const printed = legible(like.colors["code-plain"], printedOn, TEXT, ink);
  // Text that is selected in a terminal is on this one.
  const selected =
    under(printed, (less) => mix(panel, track, 0.45 * (1 - less))) ?? panel;
  const each = <T extends ColorToken>(
    tokens: readonly T[],
    needed: number,
    on: readonly string[],
  ) =>
    Object.fromEntries(
      tokens.map((token) => [
        token,
        legible(like.colors[token], on, needed, ink),
      ]),
    ) as Record<T, string>;
  return {
    name,
    scheme: like.scheme,
    leastContrast,
    colors: {
      ground,
      panel,
      "panel-edge": edge,
      card,
      "card-edge": edge,
      "card-edge-strong": more(0.26),
      control: card,
      raised,
      well: ground,
      "well-edge": more(0.22),
      own,
      "own-edge": mix(own, track, 0.2),
      ink,
      "ink-soft": ink_soft,
      action: like.colors.action,
      "action-ink": like.colors["action-ink"],
      waiting,
      track,
      focus: legible(track, grounds, SHAPE, ink),
      link: legible(track, grounds, TEXT, ink),
      branch: legible(more(0.4), grounds, SHAPE, ink),
      meter: more(0.7),
      "meter-rest": edge,
      ...each(WRITTEN, TEXT, grounds),
      ...lines,
      ...words,
      "activity-1": more(0.06),
      "activity-2": mix(panel, selected, 0.55),
      "activity-3": selected,
      "activity-4": mix(panel, track, 0.7),
      "activity-5": track,
      ...each(PRINTED, TEXT, [...printedOn, ...Object.values(words)]),
      // files.css has another colour for it where the words have changed.
      ...each(["code-comment"], TEXT, printedOn),
      ...each(IDENTITIES, SHAPE, grounds),
      "identity-ink": like.colors["identity-ink"],
    },
  };
}

/** The first ground, from what is wanted to nothing of it, that `text` can be read on. */
function under(
  text: string,
  ground: (less: number) => string,
): string | undefined {
  for (let less = 0; less <= 1; less += 0.1)
    if (contrast(text, ground(less)) >= TEXT) return ground(less);
  return undefined;
}
