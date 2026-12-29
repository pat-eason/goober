import type { Session, WebContents } from "electron";
import { expect, test } from "vitest";
import { externalAddress, localAddress } from "../preload/address.ts";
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

test("http is only for this Mac, whatever an address looks like", () => {
  for (const [address, means] of [
    ["http://localhost:3000/a?b=1", "http://localhost:3000/a?b=1"],
    ["HTTP://LOCALHOST", "http://localhost/"],
    ["http://app.localhost:8080", "http://app.localhost:8080/"],
    ["http://127.0.0.1:5173", "http://127.0.0.1:5173/"],
    ["http://127.255.0.9", "http://127.255.0.9/"],
    ["http://[::1]:3000", "http://[::1]:3000/"],
    ["http://[0:0:0:0:0:0:0:1]", "http://[::1]/"],
    // Other spellings are what they mean.
    ["http://2130706433", "http://127.0.0.1/"],
    ["http://0x7f.1", "http://127.0.0.1/"],
    ["http://0177.0.0.1", "http://127.0.0.1/"],
    ["http://127\u{3002}0\u{3002}0\u{3002}1", "http://127.0.0.1/"],
    ["http://app\u{ff0e}localhost", "http://app.localhost/"],
  ] as const)
    expect(localAddress(address), address).toBe(means);
  for (const address of [
    "http://localhost.evil.example",
    "http://localhost@evil.example",
    "http://localhost:80@evil.example",
    "http://name@localhost",
    "http://:word@localhost",
    "http://127.0.0.1.nip.io",
    "http://evillocalhost",
    "http://localhost\u{3002}evil.example",
    "http://l\u{43e}calhost",
    "http://.localhost",
    "http://localhost.",
    "http://0.0.0.0",
    "http://0",
    "http://128.0.0.1",
    "http://10.0.0.1",
    "http://169.254.169.254",
    "http://[::]",
    "http://[::ffff:127.0.0.1]",
    "http://example.com",
    "https://localhost",
    "ws://localhost",
    "file://localhost/etc/hosts",
    `http://localhost/${"x".repeat(3_000)}`,
  ])
    expect(localAddress(address), address).toBeUndefined();
  // Nothing but https goes anywhere from any other place.
  expect(externalAddress("http://localhost:3000")).toBeUndefined();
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
  const PAGE = "app://goober/index.html";
  for (const [permission, from, isMainFrame, may] of [
    ["local-fonts", PAGE, true, true],
    ["local-fonts", PAGE, false, false],
    ["local-fonts", "https://example.com/", true, false],
    ["local-fonts", "app://goober.example.com/", true, false],
    ["local-fonts", "", true, false],
    ["media", PAGE, true, false],
    ["clipboard-read", PAGE, true, false],
    ["fileSystem", PAGE, true, false],
  ] as const) {
    const asked = { requestingUrl: from, isMainFrame };
    answer = undefined;
    call(
      "setPermissionRequestHandler",
      null,
      permission,
      (given: unknown) => {
        answer = given;
      },
      asked,
    );
    expect(answer, `${permission} ${from}`).toBe(may);
    const checked = call(
      "setPermissionCheckHandler",
      null,
      permission,
      from,
      asked,
    );
    expect(checked, `${permission} ${from}`).toBe(may);
  }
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
    // This one starts a program of its own and calls it a part of the app.
    "gpu-launcher",
    "no-sandbox",
  ])
    expect(started("lang", name)).toBe(name);
});
