// bench-prefs: the benchmark window is as locked down as the real one will be.
// The app checks the same settings again on the window it really opened.

import { beforeEach, expect, test, vi } from "vitest";

const windows = vi.hoisted(() => [] as { webPreferences?: unknown }[]);

vi.mock("electron", () => ({
  app: { focus: vi.fn() },
  protocol: {},
  BrowserWindow: class {
    webContents = { setWindowOpenHandler: vi.fn(), on: vi.fn() };
    show = vi.fn();
    showInactive = vi.fn();
    focus = vi.fn();
    constructor(options: { webPreferences?: unknown }) {
      windows.push(options);
    }
  },
}));

const { createBenchWindow, CSP } = await import("./window.ts");

beforeEach(() => {
  windows.length = 0;
});

test("bench-prefs: the window is isolated, sandboxed and has no Node", () => {
  createBenchWindow({ x: 0, y: 0, width: 800, height: 600 });
  const [options] = windows;
  if (!options) throw new Error("no window was made");
  const { preload, ...preferences } =
    options.webPreferences as Electron.WebPreferences;
  expect(preferences).toEqual({
    contextIsolation: true,
    sandbox: true,
    nodeIntegration: false,
    // Off would keep a covered window drawing and hide that it was covered.
    backgroundThrottling: true,
  });
  expect(preload).toMatch(/preload\.js$/);
});

test("bench-prefs: the content policy is the production one", () => {
  expect(CSP).toBe(
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; " +
      "img-src 'self' data:; base-uri 'none'; form-action 'none'",
  );
});
