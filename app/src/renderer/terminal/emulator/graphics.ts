// Which panes draw with WebGL, and how much memory their characters may take.
//
// Chromium gives a page 16 WebGL contexts and takes the oldest one away when
// there is one more. So only so many panes have one: those that are seen, and
// of these the ones used last. The others draw with elements of the page, which
// is slower and looks the same.
//
// xterm.js keeps a picture of every character in every style and never drops
// one. The colour guard bounds how fast they come. This bounds how many there
// are: when their pages have grown too large, every pane gets new ones.

/** A pane, as far as this file cares. */
export interface Drawer {
  /** False when there is no WebGL to be had. */
  startWebgl(): boolean;
  /** Draw with elements, and give the context back. */
  stopWebgl(): void;
  /** Leave the pictures behind that were made so far. */
  renewGlyphs(generation: number): void;
}

/** A page of pictures. Only its size matters here. */
export type Sheet = Pick<HTMLCanvasElement, "width" | "height">;

export const MOST_CONTEXTS = 8;

/**
 * Pixels of all sheets together before they are given up, at 4 bytes each. A
 * few times what the characters on a large display need, and more than 512
 * colours at a usual size.
 */
export const MOST_PIXELS = 48 * 1024 * 1024;

/** A pane whose context is lost this often draws with elements from then on. */
const MOST_LOSSES = 3;
const RETRY_MS = 1000;

interface Atlas {
  sheets: Set<Sheet>;
  panes: Set<Drawer>;
}

export class Graphics {
  /** Raised when the sheets are given up. Part of what xterm.js shares by. */
  generation = 0;
  /** The panes on display. The one used last is at the end. */
  readonly #shown: Drawer[] = [];
  readonly #drawing = new Set<Drawer>();
  readonly #losses = new Map<Drawer, number>();
  readonly #atlases = new Set<Atlas>();
  #renewing = false;

  /** The pane is seen, or the user has turned to it. */
  use(pane: Drawer): void {
    this.#forget(pane);
    this.#shown.push(pane);
    this.#share();
  }

  /** It is seen no more. */
  hide(pane: Drawer): void {
    this.#forget(pane);
    this.#losses.delete(pane);
    this.#share();
  }

  isDrawing(pane: Drawer): boolean {
    return this.#drawing.has(pane);
  }

  /** The system took its context. Its text is safe, so draw it another way. */
  lost(pane: Drawer): void {
    if (!this.#drawing.has(pane)) return;
    this.#stop(pane);
    this.#losses.set(pane, (this.#losses.get(pane) ?? 0) + 1);
    // Not at once: what took one takes the next one too.
    setTimeout(() => this.#share(), RETRY_MS);
  }

  #forget(pane: Drawer): void {
    const at = this.#shown.indexOf(pane);
    if (at >= 0) this.#shown.splice(at, 1);
  }

  #share(): void {
    const wanted = this.#shown
      .filter((pane) => (this.#losses.get(pane) ?? 0) < MOST_LOSSES)
      .slice(-MOST_CONTEXTS);
    // First, so that there are never more than that.
    for (const pane of [...this.#drawing])
      if (!wanted.includes(pane)) this.#stop(pane);
    for (const pane of wanted) {
      if (this.#drawing.has(pane)) continue;
      this.#drawing.add(pane);
      if (pane.startWebgl()) continue;
      this.#drawing.delete(pane);
      this.#losses.set(pane, MOST_LOSSES);
    }
  }

  #stop(pane: Drawer): void {
    this.#drawing.delete(pane);
    this.#leaveAtlas(pane);
    pane.stopWebgl();
  }

  // The pictures -----------------------------------------------------------------

  /** Pixels of all sheets that are in use. */
  get pixels(): number {
    let sum = 0;
    for (const { sheets } of this.#atlases)
      for (const { width, height } of sheets) sum += width * height;
    return sum;
  }

  /** `pane` takes its pictures from the atlas that has `sheet` from now on. */
  atlasChanged(pane: Drawer, sheet: Sheet): void {
    this.#leaveAtlas(pane);
    for (const atlas of this.#atlases)
      if (atlas.sheets.has(sheet)) {
        atlas.panes.add(pane);
        return;
      }
    this.#atlases.add({ sheets: new Set([sheet]), panes: new Set([pane]) });
  }

  /** Every pane that uses an atlas says so, and one of them is enough. */
  sheetAdded(pane: Drawer, sheet: Sheet): void {
    this.#atlasOf(pane)?.sheets.add(sheet);
    if (this.#renewing || this.pixels <= MOST_PIXELS) return;
    // It is in the middle of drawing with them.
    this.#renewing = true;
    setTimeout(() => this.#renew());
  }

  sheetRemoved(pane: Drawer, sheet: Sheet): void {
    this.#atlasOf(pane)?.sheets.delete(sheet);
  }

  #renew(): void {
    this.#renewing = false;
    this.generation += 1;
    for (const pane of this.#drawing) pane.renewGlyphs(this.generation);
  }

  #atlasOf(pane: Drawer): Atlas | undefined {
    for (const atlas of this.#atlases) if (atlas.panes.has(pane)) return atlas;
    return undefined;
  }

  /** xterm.js lets go of an atlas that nobody uses. */
  #leaveAtlas(pane: Drawer): void {
    const atlas = this.#atlasOf(pane);
    atlas?.panes.delete(pane);
    if (atlas?.panes.size === 0) this.#atlases.delete(atlas);
  }
}

/** One for the page, because the contexts and the pictures are the page's. */
export const graphics = new Graphics();
