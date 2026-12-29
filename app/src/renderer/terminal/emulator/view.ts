// One terminal as the user sees it: an xterm.js emulator, what feeds it, and
// what is typed into it. It knows nothing of tabs or of React.
//
// The engine has the terminal. This shows it and can be thrown away at any
// time: a new one shows the same screen.

import { TERMINAL_LIMITS } from "@goober/protocol";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ILink, type ITerminalOptions, Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { findPaths, type PrintedPath } from "../../files/paths.ts";
import { call, EngineError, openTerminal } from "../../shell/engine.ts";
import { isKeptFromPrograms } from "../../workarea/keys.ts";
import {
  type Link,
  lineAt,
  linksAt,
  linksOnScreen,
  readLink,
} from "../input/links.ts";
import { bracketed, inspectPaste, type Paste } from "../input/paste.ts";
import { Typing } from "../input/typing.ts";
import { CREDIT, Feed } from "./feed.ts";
import { type Marking, TerminalFinder } from "./finder.ts";
import { type Drawer, graphics } from "./graphics.ts";
import { silence } from "./silence.ts";
import { takeTurn } from "./turns.ts";
import { setWidths } from "./widths.ts";

/** How it looks. Nothing of this changes what is in it. */
export interface Look
  extends Required<
    Pick<
      ITerminalOptions,
      | "fontFamily"
      | "fontSize"
      | "lineHeight"
      | "theme"
      | "minimumContrastRatio"
    >
  > {
  /** Say what is printed to a screen reader. It slows output down. */
  readAloud: boolean;
  /** Where a text is that is looked for. */
  found: Marking;
}

/** Lines that can be scrolled back to. The engine keeps about as many. */
const SCROLLBACK = 2000;
/** Room for the bar that xterm.js draws over the last column otherwise. */
const SCROLL_BAR = 14;
const SMALLEST = { cols: 2, rows: 1 };
/** Each change of the size makes a program draw all of its screen again. */
const SETTLE_MS = 80;
/** The old connection of this app may not be gone yet. */
const IN_USE_MS = 500;
/** The app says these, and not the engine. */
const NO_CONNECTION: ReadonlySet<string> = new Set([
  "not_connected",
  "connection_lost",
]);
/** Addresses behind a text, newest last. */
const MOST_HIDDEN_LINKS = 50;

/**
 * What the last pane had room for. A new program that starts with it does not
 * have to draw its screen twice.
 */
export let usualSize = { cols: 80, rows: 24 };

/** Pixels of one character, once there was one. */
let cell: { width: number; height: number } | undefined;

/** How many rows and columns fit. Undefined while nobody can say. */
export const sizeIn = (
  width: number,
  height: number,
): typeof usualSize | undefined =>
  cell && {
    cols: between((width - SCROLL_BAR) / cell.width, "cols"),
    rows: between(height / cell.height, "rows"),
  };

/** A little more, for what is just enough and was divided. */
const between = (room: number, side: "cols" | "rows"): number =>
  clamp(Math.floor(room + 1e-6), SMALLEST[side], TERMINAL_LIMITS[side]);

export type ViewState =
  | { is: "opening" }
  /** Its screen is there, and it goes on. */
  | { is: "live" }
  /** The program has ended, and this is everything that it printed. */
  | { is: "finished" }
  /** The connection to the engine is gone. What was on the screen stays. */
  | { is: "lost" }
  /** The engine did not let this view have it. `code` says why. */
  | { is: "refused"; code: string };

/**
 * Not the title that a program gives itself, and not its bell. Whatever is
 * printed can have them in it, also a file that somebody else wrote. The title of
 * a coding tool comes from the engine, which has cleaned it.
 */
/** What opens the file with this path, if there is one that can be opened. */
export type FindFile = (
  path: Pick<PrintedPath, "path" | "line">,
) => Promise<(() => void) | undefined>;

export interface ViewEvents {
  state(state: ViewState): void;
  /** The user has to look at this before it goes in. See `insert`. */
  paste(paste: Paste): void;
  /** The user clicked an address. */
  link(link: Link): void;
  /** The pointer is on a line with a path in it. See `FindFile`. */
  file: FindFile;
  /** What was typed did not arrive. */
  untyped(code: string): void;
}

export class TerminalView implements Drawer {
  readonly id: string;
  readonly term: Terminal;
  readonly finder: TerminalFinder;
  /** Undefined until there is a port. The benchmark reads its numbers. */
  feed: Feed | undefined;
  state: ViewState = { is: "opening" };
  /** When something was printed last. */
  movedAt = 0;

  readonly #events: ViewEvents;
  readonly #typing: Typing;
  readonly #guarded: boolean;
  readonly #hiddenLinks = new Set<string>();
  readonly #resizes = new ResizeObserver(() => this.#settle());
  #look: Look;
  #place: HTMLElement | undefined;
  #webgl: WebglAddon | undefined;
  #drawsAgain = false;
  #shown = false;
  #held = false;
  /** Lets the next view open, until this one has drawn its screen. */
  #opened: (() => void) | undefined;
  #wantsFocus = false;
  /** The size can change only once the screen as it was has been drawn. */
  #restored = false;
  #attempt = 0;
  #settling: ReturnType<typeof setTimeout> | undefined;
  /** The mouse event under way is for the app, so no program hears of it. */
  #mouseIsOurs = false;
  #disposed = false;

  constructor(id: string, look: Look, events: ViewEvents, guarded = true) {
    this.id = id;
    this.#look = look;
    this.#events = events;
    this.#guarded = guarded;
    this.#typing = new Typing(
      (data) => call("terminal.input", { id, data }),
      (error) => events.untyped(codeOf(error)),
    );
    const { readAloud, found: _, ...drawn } = look;
    this.term = new Terminal({
      // For the widths of characters. It is the same in every version.
      allowProposedApi: true,
      ...drawn,
      fontWeight: 400,
      fontWeightBold: 500,
      screenReaderMode: readAloud,
      scrollback: SCROLLBACK,
      // The right button does not select, and nothing moves the cursor of a
      // program by making up arrow keys.
      rightClickSelectsWord: false,
      altClickMovesCursor: false,
      linkHandler: {
        activate: (event, address) => this.#clicked(event, readLink(address)),
        hover: (_event, address) => this.#point(address),
        leave: () => this.#point(),
      },
    });
    const { term } = this;
    this.finder = new TerminalFinder(
      term,
      () => this.#look.found,
      () => this.focus(),
    );
    silence(term.parser);
    setWidths(term);
    // Only written down, and then xterm.js draws it.
    term.parser.registerOscHandler(8, (data) => {
      this.#noteLink(data.slice(data.indexOf(";") + 1));
      return false;
    });
    term.registerLinkProvider({
      provideLinks: (y, found) =>
        found(
          linksAt(term, y - 1).map(({ link, range }) => ({
            range,
            text: link.address,
            activate: (event) => this.#clicked(event, link),
            hover: () => this.#point(link.address),
            leave: () => this.#point(),
          })),
        ),
    });
    term.registerLinkProvider({
      provideLinks: (y, found) => {
        this.#filesAt(y - 1).then(found, () => found(undefined));
      },
    });
    term.onData((data) => this.#fromUser(data));
    // An old way to report the mouse, in bytes. Beyond the 95th column they are
    // no text, and the engine takes only that.
    term.onBinary((data) => {
      if (/^\p{ASCII}*$/u.test(data)) this.#fromUser(data);
    });
    term.attachCustomKeyEventHandler((event) => this.#forProgram(event));
  }

  // Its place in the page ---------------------------------------------------------

  /** Put it into `place` and connect it. */
  async open(place: HTMLElement): Promise<void> {
    this.#place = place;
    await fontsReady(this.#look);
    const done = await takeTurn();
    if (this.#disposed) {
      done();
      return;
    }
    this.#opened = done;
    this.term.open(place);
    const listen = { capture: true };
    place.addEventListener("paste", (event) => this.#pasted(event), listen);
    place.addEventListener("beforeinput", (e) => this.#inserted(e), listen);
    for (const kind of ["mousedown", "mouseup", "mousemove"] as const)
      place.addEventListener(
        kind,
        (event) => {
          this.#mouseIsOurs = event.metaKey;
          // For this event alone, or what is typed next would be lost.
          setTimeout(() => {
            this.#mouseIsOurs = false;
          });
        },
        listen,
      );
    // It is told to a canvas, so it can only be heard on the way there.
    place.addEventListener(
      "webglcontextlost",
      () => graphics.lost(this),
      listen,
    );
    this.#resizes.observe(place);
    if (this.#shown) graphics.use(this);
    // Also one that has ended says what the next one will have room for.
    this.#measure();
    // Whoever has gone on typing somewhere else meanwhile stays there.
    const { activeElement } = document;
    if (this.#wantsFocus && (activeElement?.contains(place) ?? true))
      this.focus();
    this.#wantsFocus = false;
    void this.connect();
  }

  /** Whether it can be seen. One that cannot goes on, and draws nothing. */
  show(shown: boolean): void {
    if (shown === this.#shown) return;
    this.#shown = shown;
    if (this.term.element === undefined) return;
    if (shown) {
      graphics.use(this);
      this.#fit();
    } else graphics.hide(this);
  }

  /**
   * Keep the size that it has while its place is being made larger and smaller
   * by hand. The program hears of one change when that is over, and of none if
   * it has as much room as before.
   */
  hold(held: boolean): void {
    if (held === this.#held) return;
    this.#held = held;
    this.#fit();
  }

  /** Take the keyboard there, now or as soon as it is open. */
  focus(): void {
    this.#wantsFocus = this.term.element === undefined;
    if (this.#wantsFocus) return;
    this.term.focus();
    if (this.#shown) graphics.use(this);
  }

  async setLook(look: Look): Promise<void> {
    this.#look = look;
    await fontsReady(look);
    if (this.#disposed || this.#look !== look) return;
    const { readAloud, found: _, ...drawn } = look;
    Object.assign(this.term.options, drawn, { screenReaderMode: readAloud });
    this.#fit();
  }

  dispose(): void {
    this.#disposed = true;
    this.#attempt += 1;
    this.finder.end();
    this.#opened?.();
    this.feed?.close();
    clearTimeout(this.#settling);
    this.#resizes.disconnect();
    graphics.hide(this);
    this.term.dispose();
  }

  /** Once the size of its place has stopped changing. */
  #settle(): void {
    clearTimeout(this.#settling);
    this.#settling = setTimeout(() => this.#fit(), SETTLE_MS);
  }

  /** How large a character is. False while nothing is on display. */
  #measure(): boolean {
    const { cols, rows, element } = this.term;
    const screen = element?.querySelector(".xterm-screen");
    const { width = 0, height = 0 } = screen?.getBoundingClientRect() ?? {};
    if (width === 0 || height === 0) return false;
    cell = { width: width / cols, height: height / rows };
    return true;
  }

  /** As many rows and columns as there is room for, here and in the engine. */
  #fit(): void {
    const { term } = this;
    if (!this.#shown || !this.#restored || this.#held || !this.#place) return;
    const { clientWidth, clientHeight } = this.#place;
    if (clientWidth === 0 || !this.#measure()) return;
    usualSize = sizeIn(clientWidth, clientHeight) ?? usualSize;
    const { cols, rows } = usualSize;
    if (cols === term.cols && rows === term.rows) return;
    term.resize(cols, rows);
    if (this.state.is !== "live") return;
    // It may have ended just now, and then it has no size to change.
    call("terminal.resize", { id: this.id, cols, rows }).catch(() => {});
  }

  // Its output ---------------------------------------------------------------------

  /** Show the terminal as it is now. Also after the connection was lost. */
  async connect(): Promise<void> {
    this.#attempt += 1;
    const attempt = this.#attempt;
    this.feed?.close();
    this.#restored = false;
    this.#setState({ is: "opening" });
    for (let triedBefore = false; ; triedBefore = true) {
      const end = await this.#attach(attempt);
      if (attempt !== this.#attempt) return;
      if (end.is === "refused" && end.code === "terminal_in_use") {
        if (!triedBefore) {
          await new Promise((resolve) => setTimeout(resolve, IN_USE_MS));
          if (attempt === this.#attempt) continue;
          return;
        }
      }
      this.#setState(end);
      return;
    }
  }

  /** Resolves when it is over, with how it ended. */
  async #attach(attempt: number): Promise<ViewState> {
    const port = await openTerminal(this.id, CREDIT);
    if (attempt !== this.#attempt) {
      port.close();
      return { is: "lost" };
    }
    return new Promise((resolve) => {
      this.feed = new Feed(
        port,
        this.term,
        {
          restored: () => {
            this.#restored = true;
            this.#setState({ is: "live" });
            this.#fit();
          },
          moved: () => {
            this.movedAt = performance.now();
          },
          ended: (end) => {
            if (end.ended !== "refused") resolve({ is: end.ended });
            else if (NO_CONNECTION.has(end.error.code)) resolve({ is: "lost" });
            else resolve({ is: "refused", code: end.error.code });
          },
        },
        this.#guarded,
      );
    });
  }

  #setState(state: ViewState): void {
    this.state = state;
    this.#events.state(state);
    if (state.is === "opening" || !this.#opened) return;
    const done = this.#opened;
    this.#opened = undefined;
    // The next one begins once this one is on display.
    const drawn = this.term.onRender(() => {
      drawn.dispose();
      requestAnimationFrame(done);
    });
  }

  // Its input ----------------------------------------------------------------------

  /**
   * What the user typed, or asked the app to type. Also while the screen is
   * still on its way, because the program is there already.
   */
  type(data: string): void {
    const { is } = this.state;
    if (is === "live" || is === "opening") this.#typing.send(data);
  }

  #fromUser(data: string): void {
    if (!this.#mouseIsOurs) this.type(data);
  }

  /** Put a text in that the user has seen, as the program wants it. */
  insert({ text }: Paste): void {
    if (text === "") return;
    this.type(bracketed(text, this.term.modes.bracketedPasteMode));
    this.term.scrollToBottom();
  }

  /** Before xterm.js sees it, which would pass on everything that is in it. */
  #pasted(event: ClipboardEvent): void {
    event.preventDefault();
    event.stopImmediatePropagation();
    this.#offer(event.clipboardData?.getData("text/plain") ?? "");
  }

  /**
   * Text that comes neither from a key nor from the clipboard: an emoji, what
   * somebody said, what a service of the system made of a selection.
   */
  #inserted(event: InputEvent): void {
    if (!event.cancelable || !event.data) return;
    if (!inspectPaste(event.data).ask) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    this.#offer(event.data);
  }

  #offer(text: string): void {
    // Nobody is there who could get it, so there is nothing to ask.
    if (this.state.is === "finished") return;
    const paste = inspectPaste(text);
    if (paste.ask) this.#events.paste(paste);
    else this.insert(paste);
  }

  /**
   * Whether a key goes to the program. On a Mac, Command is for the app and
   * the system, with whatever other key. Everything else is for the program,
   * but for the keys that lead to the next session: a program can hardly tell
   * them from Tab alone.
   */
  #forProgram(event: KeyboardEvent): boolean {
    if (!event.metaKey) return !isKeptFromPrograms(event);
    const isSelectAll =
      event.key === "a" && !event.shiftKey && !event.altKey && !event.ctrlKey;
    if (event.type === "keydown" && isSelectAll) {
      // Of the terminal, and not of the field that xterm.js types into.
      event.preventDefault();
      this.term.selectAll();
    }
    return false;
  }

  // Links ---------------------------------------------------------------------------

  /** Whether nothing was ever printed here, or nothing of it is left. */
  isBlank(): boolean {
    const { active } = this.term.buffer;
    for (let at = 0; at < active.length; at += 1)
      if (active.getLine(at)?.translateToString(true)) return false;
    return true;
  }

  /** Every address that is on the screen, and those behind a text. */
  links(): Link[] {
    const all = new Map<string, Link>();
    for (const link of linksOnScreen(this.term)) all.set(link.address, link);
    for (const address of this.#hiddenLinks) {
      const link = readLink(address);
      if (link) all.set(link.address, link);
    }
    return [...all.values()];
  }

  #noteLink(address: string): void {
    if (readLink(address) === undefined) return;
    this.#hiddenLinks.delete(address);
    this.#hiddenLinks.add(address);
    if (this.#hiddenLinks.size <= MOST_HIDDEN_LINKS) return;
    const [oldest] = this.#hiddenLinks;
    if (oldest !== undefined) this.#hiddenLinks.delete(oldest);
  }

  #clicked(event: MouseEvent, link: Link | undefined): void {
    // A program that follows the mouse has got this click. Then a link takes
    // the Command key too, which keeps the click from the program.
    const taken = this.term.modes.mouseTrackingMode !== "none";
    if (link && (!taken || event.metaKey)) this.#events.link(link);
  }

  /**
   * The files in the line that row `y` is a part of. They always take the Command
   * key: a click in the text is for selecting it, or for the program.
   */
  async #filesAt(y: number): Promise<ILink[]> {
    const { text, rangeOf } = lineAt(this.term, y);
    const found = findPaths(text).map(async (it): Promise<ILink[]> => {
      const range = rangeOf(it.at, it.length);
      const open = range && (await this.#events.file(it));
      if (!range || !open) return [];
      return [
        {
          range,
          text: it.path,
          activate: (event) => {
            if (event.metaKey) open();
          },
          hover: () => this.#point("Hold Command and click to open this file"),
          leave: () => this.#point(),
        },
      ];
    });
    return (await Promise.all(found)).flat();
  }

  #point(address?: string): void {
    if (address === undefined) this.term.element?.removeAttribute("title");
    else this.term.element?.setAttribute("title", address);
  }

  // Drawing -------------------------------------------------------------------------

  startWebgl(): boolean {
    const addon = new WebglAddon();
    addon.onChangeTextureAtlas((sheet) => graphics.atlasChanged(this, sheet));
    addon.onAddTextureAtlasCanvas((sheet) => graphics.sheetAdded(this, sheet));
    addon.onRemoveTextureAtlasCanvas((sheet) => {
      graphics.sheetRemoved(this, sheet);
      this.#drawAgain();
    });
    try {
      this.term.loadAddon(addon);
    } catch {
      addon.dispose();
      return false;
    }
    this.#webgl = addon;
    // It took its first atlas before anybody could listen.
    const sheet = addon.textureAtlas;
    if (sheet) graphics.atlasChanged(this, sheet);
    return true;
  }

  /**
   * Sheets that are full become one in the middle of a frame. What was placed
   * before that is looked for where it was, and is missing from the picture.
   * xterm.js makes up for it in the next frame, and when the output has just
   * stopped there would be none.
   */
  #drawAgain(): void {
    if (this.#drawsAgain) return;
    this.#drawsAgain = true;
    setTimeout(() => {
      this.#drawsAgain = false;
      if (!this.#disposed) this.term.refresh(0, this.term.rows - 1);
    });
  }

  stopWebgl(): void {
    const contexts = [
      ...(this.term.element?.querySelectorAll("canvas") ?? []),
    ].map((canvas) => canvas.getContext("webgl2"));
    this.#webgl?.dispose();
    this.#webgl = undefined;
    // Otherwise it counts until the next garbage collection.
    for (const context of contexts)
      context?.getExtension("WEBGL_lose_context")?.loseContext();
  }
}

const clamp = (value: number, least: number, most: number): number =>
  Math.min(most, Math.max(least, value));

const codeOf = (error: unknown): string =>
  error instanceof EngineError ? error.code : "internal";

/** xterm.js measures a character once, so the font has to be there by then. */
async function fontsReady({ fontFamily }: Look): Promise<void> {
  const weights = [400, 500];
  await Promise.allSettled(
    weights.map((weight) => document.fonts.load(`${weight} 1em ${fontFamily}`)),
  );
}
