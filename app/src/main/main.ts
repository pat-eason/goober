// The main process: decides where to work, holds the link to the engine and
// opens the window.

import { mkdirSync } from "node:fs";
import { join } from "node:path";
import {
  app,
  BrowserWindow,
  ipcMain,
  powerMonitor,
  protocol,
  session as sessions,
  shell,
} from "electron";
import type { MenuChoice } from "../preload/api.ts";
import { loadBundle, respond, SCHEME } from "./bundle.ts";
import { chooseFolder } from "./dialogs/folder.ts";
import { Link } from "./engine/link.ts";
import { startEngine } from "./engine/start.ts";
import { noted, settleEngine } from "./engine/update.ts";
import {
  confine,
  inspectionSwitch,
  lockDown,
  RESOLVE_NOTHING,
} from "./hardening.ts";
import { Pages } from "./ipc.ts";
import { LookNote } from "./look.ts";
import { setMenu } from "./menu.ts";
import { Mac } from "./notifications/mac.ts";
import { Notifier } from "./notifications/notifier.ts";
import { WaitingWatch } from "./notifications/watch.ts";
// A packaged app has another file of that directory here. See bundle.ts.
import { variant } from "./variant/development.ts";
import { createWindow } from "./window.ts";

const log = (line: string): void => console.error(`goober: ${line}`);

/** Wrong way to start it. Nothing has been written and no window is open. */
const BAD_START = 2;

function refuse(reason: string): never {
  log(reason);
  process.exit(BAD_START);
}

function prepare(): { dataDir: string; profile: string; engine: string } {
  if (!variant.devTools) {
    const name = inspectionSwitch((name) => app.commandLine.hasSwitch(name));
    if (name !== undefined) refuse(`--${name} is not allowed`);
  }
  try {
    const engine = variant.engine();
    const dataDir = variant.dataDir(engine);
    // Chromium's own files. By default they would go to a directory that is
    // named after the app, which is the live data directory whatever this one
    // is.
    const profile = join(dataDir, "app");
    mkdirSync(profile, { recursive: true, mode: 0o700 });
    return { dataDir, profile, engine };
  } catch (err) {
    const { message } = err as Error;
    variant.explain(message);
    return refuse(message);
  }
}

const { dataDir, profile, engine } = prepare();
const appears = variant.appearance();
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
  app.on("session-created", (session) => lockDown(session, !variant.devTools));
  app.on("web-contents-created", (_event, contents) => confine(contents));
  await app.whenReady();
  // Until there is a page to do it.
  let choose = (_choice: MenuChoice): void => {};
  setMenu(variant.devTools, (choice) => choose(choice));

  const { engineBuild: build } = variant;
  await settleEngine({
    dataDir,
    profile,
    build,
    mayRestart: (words) => variant.mayRestart(words),
    log,
  });
  const link = new Link({
    dataDir,
    startEngine: noted(profile, build, () =>
      startEngine(engine, variant.environment(dataDir)),
    ),
    log,
  });
  const openExternal = (address: string) => {
    shell.openExternal(address).catch(() => log("no browser to open"));
  };
  const look = new LookNote(profile, log);
  const pages = new Pages(link, ipcMain, openExternal, chooseFolder, {
    last: () => look.last,
    keep(contents, value) {
      if (look.keep(value))
        BrowserWindow.fromWebContents(contents)?.setBackgroundColor(
          look.ground,
        );
    },
  });
  choose = (choice) => pages.menu(choice);
  powerMonitor.on("suspend", () => pages.sleep(true));
  powerMonitor.on("resume", () => pages.sleep(false));
  // In memory only. What the user sets is kept by the engine, and nothing of a
  // page, a worker or a cache is left for the next version.
  const session = sessions.fromPartition("goober", { cache: false });
  const bundle = loadBundle(join(__dirname, "renderer"));
  session.protocol.handle(SCHEME, (request) => respond(bundle, request));

  const mac = new Mac(variant.notifies);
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
      devTools: variant.devTools,
      appearance: appears,
      ground: look.ground,
    });
    pages.admit(window.webContents);
    // Its name is the app's and never that of a page.
    window.on("page-title-updated", (event) => event.preventDefault());
    mac.name(window);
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
    look.flush();
    void link.close().finally(() => app.exit(0));
  });

  const notifier = new Notifier({
    desktop: mac,
    invoke: (method, params) => link.invoke(method, params),
    goTo(id) {
      show();
      // The app that was in front stays there otherwise.
      if (appears === "shown") app.focus({ steal: true });
      pages.notified({ show: id });
    },
    failed: () => pages.notified({ failed: true }),
    log,
  });
  app.on("browser-window-focus", () => notifier.inFront());
  new WaitingWatch(link, (all) => notifier.take(all)).start();

  link.open();
  show();
}

run().catch((err: Error) => {
  log(err.message);
  app.exit(1);
});
