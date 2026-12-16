import type { Session, WebContents } from "electron";
import { expect, test } from "vitest";
import { externalAddress } from "../preload/address.ts";
import { CRASHED_PAGE, START_PAGE } from "./bundle.ts";
import { confine, HARDENED, inspectionSwitch, lockDown } from "./hardening.ts";

test("pages are isolated, sandboxed and without Node", () => {
  expect(HARDENED).toEqual({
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
  });
});

const REFUSED = [
  "http://example.com",
  "file:///etc/hosts",
  "javascript:alert(1)",
  "data:text/html,x",
  "app://goober/index.html",
  "x-apple.systempreferences:",
  "ssh://example.com",
  " ",
  "",
  "//example.com",
  "https://",
  "https://name@example.com",
  "https://paypal.com:x@example.com",
  `https://example.com/${"x".repeat(3_000)}`,
];

test("only a plain https address goes to the browser", () => {
  expect(externalAddress("https://example.com")).toBe("https://example.com/");
  expect(externalAddress("HTTPS://example.com/a b")).toBe(
    "https://example.com/a%20b",
  );
  for (const address of REFUSED)
    expect(externalAddress(address), address).toBeUndefined();
});

test("a page cannot go anywhere, whatever it tries", () => {
  type Handler = (event: object) => void;
  const handlers = new Map<string, Handler>();
  let openWindow: (details: { url: string }) => unknown = () => undefined;
  let shown = START_PAGE;
  const contents = {
    setWindowOpenHandler: (handler: typeof openWindow) => {
      openWindow = handler;
    },
    on: (name: string, handler: Handler) => handlers.set(name, handler),
    getURL: () => shown,
    setWebRTCIPHandlingPolicy: (policy: string) => policies.push(policy),
  };
  const policies: string[] = [];
  confine(contents as unknown as WebContents);
  expect(policies).toEqual(["disable_non_proxied_udp"]);
  for (const url of ["https://example.com/", ...REFUSED])
    expect(openWindow({ url })).toEqual({ action: "deny" });

  const prevents = (name: string, url: string, isMainFrame = true) => {
    let prevented = false;
    const preventDefault = () => {
      prevented = true;
    };
    handlers.get(name)?.({ url, isMainFrame, preventDefault });
    return prevented;
  };
  const navigations = ["will-navigate", "will-frame-navigate"];
  for (const name of [...navigations, "will-redirect", "will-attach-webview"])
    for (const url of ["file:///etc/hosts", "https://example.com/", START_PAGE])
      expect(prevents(name, url), name).toBe(true);

  // The page that is shown after a crash has one way out, back to the app.
  shown = CRASHED_PAGE;
  for (const name of navigations) {
    expect(prevents(name, START_PAGE)).toBe(false);
    expect(prevents(name, START_PAGE, false)).toBe(true);
    for (const url of ["https://example.com/", `${START_PAGE}?x`, CRASHED_PAGE])
      expect(prevents(name, url), url).toBe(true);
  }
});

test("no permission is given and nothing is asked of the network", () => {
  const given = new Map<string, (...args: never[]) => unknown>();
  let ask: (details: { url: string }, answer: (a: unknown) => void) => void;
  const session = new Proxy(
    {
      webRequest: {
        onBeforeRequest: (handler: typeof ask) => {
          ask = handler;
        },
      },
    },
    {
      get: (target, name: string) =>
        name in target
          ? target[name as "webRequest"]
          : (handler: never) => given.set(name, handler),
    },
  );
  const cancelled = (url: string, packaged: boolean): boolean => {
    lockDown(session as unknown as Session, packaged);
    let cancel = false;
    ask({ url }, (answer) => {
      cancel = (answer as { cancel: boolean }).cancel;
    });
    return cancel;
  };
  for (const url of [
    "https://example.com/",
    "http://127.0.0.1/",
    "ws://localhost/",
    "file:///etc/hosts",
    "app://elsewhere/",
    "app://goober.example.com/",
    "blob:app://goober/x",
  ])
    for (const packaged of [true, false])
      expect(cancelled(url, packaged), url).toBe(true);
  expect(cancelled("app://goober/index.html", true)).toBe(false);
  expect(cancelled("data:image/png;base64,x", true)).toBe(false);
  expect(cancelled("devtools://devtools/x", true)).toBe(true);
  expect(cancelled("devtools://devtools/x", false)).toBe(false);

  let answer: unknown;
  const call = (name: string, ...args: unknown[]) =>
    (given.get(name) as (...args: unknown[]) => unknown)(...args);
  call("setPermissionRequestHandler", null, "media", (given: unknown) => {
    answer = given;
  });
  expect(answer).toBe(false);
  expect(call("setPermissionCheckHandler")).toBe(false);
  expect(call("setDevicePermissionHandler")).toBe(false);
});

test("the switches that open a packaged app up are found", () => {
  const started = (...names: string[]) =>
    inspectionSwitch((name) => names.includes(name));
  expect(started()).toBeUndefined();
  expect(started("lang", "use-mock-keychain")).toBeUndefined();
  for (const name of [
    "remote-debugging-port",
    "remote-debugging-pipe",
    "inspect",
    "inspect-brk",
  ])
    expect(started("lang", name)).toBe(name);
});
