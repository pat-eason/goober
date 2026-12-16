import { BrowserWindow, type Session } from "electron";
import { CRASHED_PAGE, START_PAGE } from "./bundle.ts";
import { HARDENED } from "./hardening.ts";

/**
 * How a window appears. The other two are for development: `inactive` leaves
 * the keyboard where it is, and `hidden` shows nothing at all.
 */
export type Appearance = "shown" | "inactive" | "hidden";

/** Chromium's `ERR_ABORTED`: refused or replaced, and the old page is there. */
const ABORTED = -3;

/** A page that crashes again this soon would go on doing that. */
const TOO_SOON = 60_000;

export function createWindow(options: {
  session: Session;
  preload: string;
  devTools: boolean;
  appearance: Appearance;
}): BrowserWindow {
  const window = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 480,
    minHeight: 400,
    title: "Goober",
    show: false,
    // The window buttons sit in the app's own top bar, which leaves room for
    // them. They are centred on its height.
    titleBarStyle: "hiddenInset",
    trafficLightPosition: { x: 17, y: 17 },
    // Seen for a moment before the page has drawn itself: the ground colour of
    // the standard palette.
    backgroundColor: "#101011",
    webPreferences: {
      ...HARDENED,
      session: options.session,
      preload: options.preload,
      devTools: options.devTools,
    },
  });
  window.once("ready-to-show", () => {
    if (options.appearance === "shown") window.show();
    if (options.appearance === "inactive") window.showInactive();
  });
  keepAlive(window);
  open(window, START_PAGE);
  return window;
}

/** Failing to is reported by `did-fail-load`, so nobody waits for the answer. */
function open(window: BrowserWindow, page: string): void {
  if (!window.isDestroyed()) window.loadURL(page).catch(() => {});
}

/** Never leave the user with an empty window. */
function keepAlive(window: BrowserWindow): void {
  const { webContents } = window;
  // A page that tries to go elsewhere by itself gets an error in its place
  // without anybody being asked. The app does not do that.
  webContents.on("did-fail-load", (_event, code, _text, address, isMain) => {
    if (isMain && code !== ABORTED && address !== START_PAGE)
      open(window, START_PAGE);
  });

  let crashed = Number.NEGATIVE_INFINITY;
  webContents.on("render-process-gone", (_event, { reason }) => {
    // The plain page has nothing that could go better the next time.
    if (reason === "clean-exit" || webContents.getURL() === CRASHED_PAGE)
      return;
    const now = performance.now();
    const page = now - crashed < TOO_SOON ? CRASHED_PAGE : START_PAGE;
    crashed = now;
    // Not in the middle of being told that the old process has gone.
    setImmediate(() => open(window, page));
  });
}
