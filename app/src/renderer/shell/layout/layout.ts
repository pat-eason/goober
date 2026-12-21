// How the frame is arranged. Each choice is an attribute of the document, and
// shell.css and tokens.css do the rest. The document starts with the first of
// each.

export interface Layout {
  /** At which edge the icon strip is. */
  strip: "left" | "right" | "top" | "bottom";
  /** Icons alone, or with their names. */
  names: "icons" | "names";
  /** On which side of the screen the sidebar is. */
  sessionSide: "left" | "right";
  space: "compact" | "roomy";
}

export function applyLayout(layout: Layout): void {
  Object.assign(document.documentElement.dataset, layout);
}
