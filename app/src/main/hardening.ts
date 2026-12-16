// What a page may do: show itself and talk to the preload. See invariant I4 in
// docs/SECURITY.md.

import type { Session, WebContents, WebPreferences } from "electron";
import { ORIGIN } from "./bundle.ts";

/**
 * Most of these are Electron's defaults. They are written out so that a change
 * of a default, or of one of these, shows up in a test.
 */
export const HARDENED = {
  contextIsolation: true,
  sandbox: true,
  nodeIntegration: false,
  nodeIntegrationInWorker: false,
  nodeIntegrationInSubFrames: false,
  webSecurity: true,
  allowRunningInsecureContent: false,
  experimentalFeatures: false,
  webviewTag: false,
  navigateOnDragDrop: false,
} as const satisfies WebPreferences;

/** Longer addresses are not something a person follows. */
const MAX_ADDRESS = 2_048;

/**
 * The address to hand to the user's browser, or undefined. Only https, because
 * every other scheme can start some program, and no name or password in it,
 * because those are there to make an address look like another one.
 */
export function externalAddress(address: string): string | undefined {
  if (address.length > MAX_ADDRESS || !URL.canParse(address)) return undefined;
  const url = new URL(address);
  if (url.protocol !== "https:" || url.username || url.password)
    return undefined;
  return url.href;
}

/** No page leaves the app, opens a window or embeds another page. */
export function confine(
  contents: WebContents,
  openExternal: (address: string) => void,
): void {
  const outside = (address: string) => {
    const external = externalAddress(address);
    if (external !== undefined) openExternal(external);
  };
  contents.setWindowOpenHandler(({ url }) => {
    outside(url);
    return { action: "deny" };
  });
  // Comes first, and for frames inside the page too. Preventing it also keeps
  // `will-navigate` from coming.
  contents.on("will-frame-navigate", (event) => {
    event.preventDefault();
    if (event.isMainFrame) outside(event.url);
  });
  contents.on("will-navigate", (event) => event.preventDefault());
  contents.on("will-redirect", (event) => event.preventDefault());
  contents.on("will-attach-webview", (event) => event.preventDefault());
}

/**
 * No permission is given, and nothing is asked of the network. The content
 * policy says the same about the network. This also covers what no policy does,
 * such as a page that is not ours.
 */
export function lockDown(session: Session, packaged: boolean): void {
  session.setPermissionRequestHandler((_contents, _permission, answer) =>
    answer(false),
  );
  session.setPermissionCheckHandler(() => false);
  session.setDevicePermissionHandler(() => false);
  session.setDisplayMediaRequestHandler((_request, answer) => answer(null));
  session.webRequest.onBeforeRequest((details, answer) =>
    answer({ cancel: !isLocal(details.url, packaged) }),
  );
}

function isLocal(address: string, packaged: boolean): boolean {
  return (
    address.startsWith(`${ORIGIN}/`) ||
    address.startsWith("data:") ||
    (!packaged && address.startsWith("devtools://"))
  );
}

/** Each of these lets another program look into the app or steer it. */
const INSPECTION = [
  "remote-debugging-port",
  "remote-debugging-pipe",
  "remote-debugging-address",
  "remote-debugging-socket-name",
  "inspect",
  "inspect-brk",
  "inspect-port",
  "inspect-publish-uid",
];

/** The switch that a packaged app must not be started with, if there is one. */
export const inspectionSwitch = (
  has: (name: string) => boolean,
): string | undefined => INSPECTION.find(has);
