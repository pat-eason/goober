// The main process: decides where to work, holds the link to the engine and
// opens the window.

import { mkdirSync } from "node:fs";
import { userInfo } from "node:os";
import { join } from "node:path";
import {
  app,
  type BrowserWindow,
  dialog,
  ipcMain,
  protocol,
  session as sessions,
  shell,
} from "electron";
import { loadBundle, respond, SCHEME } from "./bundle.ts";
import { askEngine, resolveDataDir } from "./data-dir.ts";
import { chooseFolder } from "./dialogs/folder.ts";
import { Link } from "./engine/link.ts";
import { engineEnvironment, findEngine, startEngine } from "./engine/start.ts";
import {
  confine,
  inspectionSwitch,
  lockDown,
  RESOLVE_NOTHING,
} from "./hardening.ts";
import { Pages } from "./ipc.ts";
import { setMenu } from "./menu.ts";
import { type Appearance, createWindow } from "./window.ts";

const log = (line: string): void => console.error(`goober: ${line}`);

/** Wrong way to start it. Nothing has been written and no window is open. */
const BAD_START = 2;

function refuse(reason: string): never {
  log(reason);
  process.exit(BAD_START);
}

/** Whoever opened a packaged app from the Finder sees no log. */
function explain(reason: string): void {
  if (app.isPackaged) dialog.showErrorBox("Goober can't start", reason);
}

/** For development. A packaged app always shows its window. */
function appearance(): Appearance {
  const wish = app.isPackaged ? undefined : process.env.GOOBER_WINDOW;
  return wish === "hidden" || wish === "inactive" ? wish : "shown";
}

function prepare(): { dataDir: string; profile: string; engine: string } {
  const packaged = app.isPackaged;
  if (packaged) {
    const name = inspectionSwitch((name) => app.commandLine.hasSwitch(name));
    if (name !== undefined) refuse(`--${name} is not allowed`);
  }
  try {
    const engine = findEngine({
      packaged,
      resources: process.resourcesPath,
      env: process.env,
    });
    const { homedir } = userInfo();
    const homes = [process.env.HOME, homedir];
    const dataDir = resolveDataDir({
      env: process.env,
      packaged,
      homes: homes.filter((home) => home !== undefined),
      // Only the engine knows where the live data directory is.
      askEngine: () => askEngine(engine, homedir),
    });
    // Chromium's own files. By default they would go to a directory that is
    // named after the app, which is the live data directory whatever this one
    // is.
    const profile = join(dataDir, "app");
    mkdirSync(profile, { recursive: true, mode: 0o700 });
    return { dataDir, profile, engine };
  } catch (err) {
    const { message } = err as Error;
    explain(message);
    return refuse(message);
  }
}

const { dataDir, profile, engine } = prepare();
const appears = appearance();
// Before anything else, or the app takes the keyboard as it starts.
if (appears !== "shown") app.setActivationPolicy("accessory");

app.setPath("userData", profile);
app.setName("Goober");
// Chromium makes a key for cookies and puts it in the login Keychain. The app
// has no cookies, and must not touch the Keychain at all: that is the engine's.
app.commandLine.appendSwitch("use-mock-keychain");
app.commandLine.appendSwitch("host-resolver-rules", RESOLVE_NOTHING);
app.enableSandbox();
protocol.registerSchemesAsPrivileged([
  { scheme: SCHEME, privileges: { standard: true, secure: true } },
]);

// The lock belongs to the profile above, so there is one app for each data
// directory. The second one leaves before it looks for an engine.
if (!app.requestSingleInstanceLock()) {
  log("already running");
  process.exit(0);
}

async function run(): Promise<void> {
  // Both come before any page. They hold for everything that ever gets one,
  // not only for the window below.
  app.on("session-created", (session) => lockDown(session, app.isPackaged));
  app.on("web-contents-created", (_event, contents) => confine(contents));
  await app.whenReady();
  setMenu(!app.isPackaged);

  const link = new Link({
    dataDir,
    startEngine: () =>
      startEngine(engine, engineEnvironment(process.env, dataDir)),
    log,
  });
  const openExternal = (address: string) => {
    shell.openExternal(address).catch(() => log("no browser to open"));
  };
  const pages = new Pages(link, ipcMain, openExternal, chooseFolder);
  // In memory only. What the user sets is kept by the engine, and nothing of a
  // page, a worker or a cache is left for the next version.
  const session = sessions.fromPartition("goober", { cache: false });
  const bundle = loadBundle(join(__dirname, "renderer"));
  session.protocol.handle(SCHEME, (request) => respond(bundle, request));

  let window: BrowserWindow | undefined;
  const show = () => {
    if (window !== undefined) {
      if (window.isMinimized()) window.restore();
      if (appears === "shown") window.focus();
      return;
    }
    window = createWindow({
      session,
      preload: join(__dirname, "preload.cjs"),
      devTools: !app.isPackaged,
      appearance: appears,
    });
    pages.admit(window.webContents);
    window.once("closed", () => {
      window = undefined;
    });
  };
  app.on("second-instance", show);
  app.on("activate", show);
  // As is usual on macOS, the app stays when its window is closed.
  app.on("window-all-closed", () => {});

  // The windows are closed by now, and only the link is left to let go of.
  app.on("will-quit", (event) => {
    event.preventDefault();
    void link.close().finally(() => app.exit(0));
  });

  link.open();
  show();
}

run().catch((err: Error) => {
  log(err.message);
  app.exit(1);
});
