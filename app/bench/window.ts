import { join } from "node:path";
import { app, BrowserWindow, protocol, type WebPreferences } from "electron";

export const ORIGIN = "app://bench";

/** Same hardening as production (I4). Nothing here may be relaxed to measure. */
export const webPreferences = {
  contextIsolation: true,
  sandbox: true,
  nodeIntegration: false,
  // Left on, as it will be in production. Turning it off would also make the
  // page claim to be visible while it is covered, and the guard relies on that.
  backgroundThrottling: true,
} satisfies WebPreferences;

/** The policy of I4. xterm.js needs the inline styles. */
export const CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "base-uri 'none'",
  "form-action 'none'",
].join("; ");

const FILES: Record<string, string> = {
  "/index.html": "text/html; charset=utf-8",
  "/renderer.js": "text/javascript; charset=utf-8",
  "/xterm.css": "text/css; charset=utf-8",
};

/** Call before the app is ready. */
export function registerScheme(): void {
  protocol.registerSchemesAsPrivileged([
    { scheme: "app", privileges: { standard: true, secure: true } },
  ]);
}

export function serveFiles(read: (path: string) => Buffer): void {
  protocol.handle("app", (request) => {
    const url = new URL(request.url);
    const type = FILES[url.pathname];
    if (`${url.protocol}//${url.host}` !== ORIGIN || type === undefined)
      return new Response(null, { status: 404 });
    const body = new Uint8Array(read(join(__dirname, url.pathname)));
    return new Response(body, {
      headers: { "Content-Type": type, "Content-Security-Policy": CSP },
    });
  });
}

export function createBenchWindow(
  area: Electron.Rectangle,
  { title = "Goober benchmark", background = false } = {},
): BrowserWindow {
  const window = new BrowserWindow({
    ...area,
    title,
    show: false,
    // Nothing can cover it by accident. A hidden window stops drawing.
    alwaysOnTop: true,
    backgroundColor: "#111111",
    webPreferences: {
      ...webPreferences,
      preload: join(__dirname, "preload.js"),
    },
  });
  window.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  window.webContents.on("will-navigate", (event) => event.preventDefault());
  if (background) {
    window.showInactive();
  } else {
    window.show();
    // The command that started this is in a terminal, so the app has to ask.
    app.focus({ steal: true });
    window.focus();
  }
  return window;
}
