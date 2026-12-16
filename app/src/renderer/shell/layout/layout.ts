// How the frame is arranged. Each choice is an attribute of the document, and
// shell.css and tokens.css do the rest.

const CHOICES = {
  /** At which edge the icon strip is. */
  strip: ["left", "right", "top", "bottom"],
  /** Icons alone, or with their names. */
  names: ["icons", "names"],
  /** On which side of the screen the sidebar is. */
  sessionSide: ["left", "right"],
  space: ["compact", "roomy"],
} as const;

export type Layout = {
  [Choice in keyof typeof CHOICES]: (typeof CHOICES)[Choice][number];
};

/** The document starts with these, so there is nothing to apply at the start. */
export const STANDARD: Layout = {
  strip: "left",
  names: "icons",
  sessionSide: "left",
  space: "compact",
};

export function applyLayout(change: Partial<Layout>): void {
  Object.assign(document.documentElement.dataset, change);
}
