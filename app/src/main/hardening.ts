// What a page may do: show itself and talk to the preload. See invariant I4 in
// docs/SECURITY.md.

import type { Session, WebContents, WebPreferences } from "electron";
import { CRASHED_PAGE, ORIGIN, START_PAGE } from "./bundle.ts";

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

/**
 * For Chromium's `--host-resolver-rules`: no name leads anywhere, and no
 * number that stands in place of one. It is the floor under everything else
 * that keeps the app off the network, and holds for what Chromium does by
 * itself too. Only WebRTC over UDP gets around it, which `confine` sees to.
 *
 * It is for the whole app. A part that is meant to reach the network some day
 * cannot be let through here for its own session alone.
 */
export const RESOLVE_NOTHING = "MAP * ~NOTFOUND";

/**
 * No page leaves the app, opens a window or embeds another page. A link to
 * somewhere else takes another way, which needs a click: see preload/links.ts.
 */
export function confine(contents: WebContents): void {
  // Only through a proxy, and there is none.
  contents.setWebRTCIPHandlingPolicy("disable_non_proxied_udp");
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  const stay = (event: {
    url: string;
    isMainFrame: boolean;
    preventDefault(): void;
  }) => {
    const again =
      contents.getURL() === CRASHED_PAGE &&
      event.isMainFrame &&
      event.url === START_PAGE;
    if (!again) event.preventDefault();
  };
  // The first one comes first, and for frames inside the page too.
  contents.on("will-frame-navigate", stay);
  contents.on("will-navigate", stay);
  contents.on("will-redirect", (event) => event.preventDefault());
  contents.on("will-attach-webview", (event) => event.preventDefault());
}

/**
 * Our own page may see which fonts this Mac has, so that the user can choose one.
 * No other page gets that, and a page gets nothing else.
 */
const mayAsk = (permission: string, from: string, isMainFrame: boolean) =>
  permission === "local-fonts" &&
  isMainFrame &&
  (from === ORIGIN || from.startsWith(`${ORIGIN}/`));

/**
 * One permission is given, no file is saved, and no request leaves. The policies
 * in bundle.ts say the same about requests. This also holds for a page that is
 * not ours and has no policy.
 *
 * Not everything on the network is a request. WebRTC, WebTransport, looking up
 * a name and signing in with another site are not reported here.
 */
export function lockDown(session: Session, packaged: boolean): void {
  session.on("will-download", (event) => event.preventDefault());
  session.setPermissionRequestHandler((_contents, permission, answer, asked) =>
    answer(mayAsk(permission, asked.requestingUrl, asked.isMainFrame)),
  );
  session.setPermissionCheckHandler((_contents, permission, from, asked) =>
    mayAsk(permission, from, asked.isMainFrame),
  );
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

/**
 * Each of these lets another program look into the app or steer it, puts one in
 * the place of a part of it, or switches off what keeps a page in. Whoever can
 * give the app a switch can start programs anyway, but not as a part of Goober.
 */
const INSPECTION = [
  "remote-debugging-port",
  "remote-debugging-pipe",
  "remote-debugging-address",
  "remote-debugging-socket-name",
  "inspect",
  "inspect-brk",
  "inspect-port",
  "inspect-publish-uid",
  "inspect-wait",
  "wait-for-debugger",
  "wait-for-debugger-children",
  "gpu-launcher",
  "renderer-cmd-prefix",
  "utility-cmd-prefix",
  "browser-subprocess-path",
  "load-extension",
  "no-sandbox",
  "disable-web-security",
];

/** The switch that a packaged app must not be started with, if there is one. */
export const inspectionSwitch = (
  has: (name: string) => boolean,
): string | undefined => INSPECTION.find(has);
