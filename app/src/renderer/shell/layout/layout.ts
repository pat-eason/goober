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

/** In pixels. For the look, and while the user is still choosing. */
export function applySidebarWidth(width: number): void {
  document.documentElement.style.setProperty("--size-sidebar", `${width}px`);
}

/** Of the width of the window, as in tokens.css. */
export const MOST_SIDEBAR = 0.4;

export function applyLayout(layout: Layout): void {
  Object.assign(document.documentElement.dataset, layout);
}
