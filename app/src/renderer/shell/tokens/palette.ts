/**
 * The colours of the app, each named after what it is for. Every palette gives
 * a value to every one of them, so a component that uses these and no value of
 * its own looks right in all of them. They are CSS variables of the same name
 * with `--color-` in front.
 */
export const COLORS = [
  // Surfaces, from the window to what stands out most.
  "ground",
  "panel",
  "panel-edge",
  "card",
  "card-edge",
  "card-edge-strong",
  "control",
  "raised",
  // Where something is typed or printed: inputs, terminals, code.
  "well",
  "well-edge",
  // Text. Nothing that must be read is fainter than `ink-soft`.
  "ink",
  "ink-soft",
  // The main button.
  "action",
  "action-ink",
  // Waiting on the user, and nothing else, ever.
  "waiting",
  // Running, focus, charts, checkboxes.
  "track",
  // Threads and branches.
  "branch",
  "meter",
  "meter-rest",
  "added",
  "added-line",
  "removed",
  "removed-line",
  "error",
  // Few to many.
  "activity-1",
  "activity-2",
  "activity-3",
  "activity-4",
  "activity-5",
  "code-plain",
  "code-keyword",
  "code-string",
  "code-type",
  "code-tag",
  "code-call",
  "code-number",
  "code-comment",
  // The colours a channel or project can have, by the names the engine stores.
  "identity-rose",
  "identity-lilac",
  "identity-periwinkle",
  "identity-sky",
  "identity-mint",
  "identity-sage",
  "identity-sand",
  "identity-grey",
  // What is drawn on top of one of those.
  "identity-ink",
] as const;

export type ColorToken = (typeof COLORS)[number];

export interface Palette {
  /** Ends up in `data-palette`. */
  name: string;
  /** Which set of scroll bars and other native parts goes with it. */
  scheme: "dark" | "light";
  colors: Readonly<Record<ColorToken, string>>;
}

/** Show the whole app in this palette, at once. */
export function applyPalette(palette: Palette): void {
  const root = document.documentElement;
  root.dataset.palette = palette.name;
  root.style.colorScheme = palette.scheme;
  for (const token of COLORS)
    root.style.setProperty(`--color-${token}`, palette.colors[token]);
}
