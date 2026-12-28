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
  // What the user has said in a chat, apart from what the agents say.
  "own",
  "own-edge",
  // Text. Nothing that must be read is fainter than `ink-soft`.
  "ink",
  "ink-soft",
  // The main button.
  "action",
  "action-ink",
  // Waiting on the user, and nothing else, ever.
  "waiting",
  // Running and charts. For lines and dots, which can be seen where a text of
  // the same colour could not be read.
  "track",
  // What has the keyboard, and what is chosen or switched on. The colour of a
  // track, except where the user's own track colour could not be seen.
  "focus",
  // Text in the colour of a track.
  "link",
  // Threads and branches.
  "branch",
  "meter",
  "meter-rest",
  "added",
  "added-line",
  // The words of that line that make the difference.
  "added-word",
  "removed",
  "removed-line",
  "removed-word",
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
  /**
   * How much the text that a program prints has to stand out from what is
   * behind it. A program chooses its colours for a dark terminal, so in some
   * palettes they have to be changed to be read. 1 leaves them as they are.
   */
  leastContrast: number;
  colors: Readonly<Record<ColorToken, string>>;
}

/** Show the whole app in this palette, at once. */
export function applyPalette(palette: Palette): void {
  const root = document.documentElement;
  root.dataset.palette = palette.name;
  root.style.colorScheme = palette.scheme;
  root.style.setProperty("--least-contrast", String(palette.leastContrast));
  for (const token of COLORS)
    root.style.setProperty(`--color-${token}`, palette.colors[token]);
  // What fades when the pointer comes would fade now too, and have its new text
  // on its old ground for as long as that takes.
  for (const each of document.getAnimations())
    if (each instanceof CSSTransition) each.finish();
}
