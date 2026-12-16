import { BrowserWindow, type Session } from "electron";
import { START_PAGE } from "./bundle.ts";
import { HARDENED } from "./hardening.ts";

/**
 * How a window appears. The other two are for development: `inactive` leaves
 * the keyboard where it is, and `hidden` shows nothing at all.
 */
export type Appearance = "shown" | "inactive" | "hidden";

/** Chromium's `ERR_ABORTED`: refused or replaced, and the old page is still there. */
const STOPPED = -3;

/** Failing to is reported by `did-fail-load`, so nobody waits for the answer. */
const open = (window: BrowserWindow): void => {
  window.loadURL(START_PAGE).catch(() => {});
};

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
  // A page that tries to go elsewhere by itself gets an error in its place
  // without anybody being asked. The app does not do that, but whatever did
  // must not leave the user with an empty window.
  window.webContents.on(
    "did-fail-load",
    (_event, code, _text, address, isMainFrame) => {
      if (isMainFrame && code !== STOPPED && address !== START_PAGE)
        open(window);
    },
  );
  open(window);
  return window;
}
