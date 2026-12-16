// An app with one page and only those of Goober's levels against the network
// that are named in LEVELS. In Goober they are all on, and one that does nothing
// would hide behind the others. They are the same constants and functions.

import { join } from "node:path";
import { app, BrowserWindow, protocol, session as sessions } from "electron";
import {
  type Bundle,
  respond,
  SCHEME,
  START_PAGE,
} from "../src/main/bundle.ts";
import {
  confine,
  HARDENED,
  lockDown,
  RESOLVE_NOTHING,
} from "../src/main/hardening.ts";

const on = new Set(process.env.LEVELS?.split(","));
/** The headers that are a level of their own. */
const HEADERS = {
  policy: "Content-Security-Policy",
  connections: "Connection-Allowlist",
};

app.setActivationPolicy("accessory");
app.setPath("userData", join(process.env.GOOBER_DATA_DIR as string, "app"));
app.commandLine.appendSwitch("use-mock-keychain");
if (on.has("names"))
  app.commandLine.appendSwitch("host-resolver-rules", RESOLVE_NOTHING);
protocol.registerSchemesAsPrivileged([
  { scheme: SCHEME, privileges: { standard: true, secure: true } },
]);

const body = new TextEncoder().encode("<!doctype html><title>x</title><body>");
const bundle: Bundle = new Map([
  ["/index.html", { type: "text/html; charset=utf-8", body }],
]);

void app.whenReady().then(() => {
  const session = sessions.fromPartition("levels", { cache: false });
  if (on.has("requests")) lockDown(session, false);
  session.protocol.handle(SCHEME, (request) => {
    const response = respond(bundle, request);
    for (const [level, header] of Object.entries(HEADERS))
      if (!on.has(level)) response.headers.delete(header);
    return response;
  });
  const window = new BrowserWindow({
    show: false,
    webPreferences: { ...HARDENED, session },
  });
  if (on.has("webrtc")) confine(window.webContents, () => {});
  void window.loadURL(START_PAGE);
});
