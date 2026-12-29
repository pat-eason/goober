import { spawn } from "node:child_process";
import { once } from "node:events";
import { readFile, stat } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { CSP } from "../src/main/bundle.ts";
import {
  attached,
  type Client,
  event,
  StubEngine,
} from "../src/main/engine/testing/stub-engine.ts";
import { MAX_SUBSCRIPTIONS } from "../src/main/ipc.ts";
import type { Cause, Delivery } from "../src/preload/api.ts";
import { ELECTRON, expect, type Goober, isRunning, test } from "./goober.ts";

const ORIGIN = "app://goober";

/** What the app said about the connection, without what it said twice. */
const states = (page: Page): Promise<string[]> =>
  page.evaluate(() =>
    window.statuses
      .map((status) => status.state)
      .filter((state, at, all) => state !== all[at - 1]),
  );

test("shell: the app starts an engine and shows that it is connected", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  // The greeting goes by the clock.
  await expect(page.locator("main h1")).toHaveText(/\S/);
  await expect(page.locator(".banner")).toHaveCount(0);
  expect(page.url()).toBe(`${ORIGIN}/index.html`);
  // Not a child of the app: it was handed to launchd.
  const pid = (await goober.enginePid()) as number;
  expect(pid).toBeGreaterThan(1);
  const answer = await page.evaluate(() => window.goober.invoke("engine.ping"));
  expect(answer).toEqual({ result: {} });
});

test("hardening: the page is isolated and has no Node", async ({ goober }) => {
  const page = await goober.launch();
  const preferences = await goober.app.evaluate(({ BrowserWindow }) => {
    const contents = BrowserWindow.getAllWindows()[0]?.webContents;
    // Not documented, and the only way to see what is really in force.
    return (
      contents as unknown as {
        getLastWebPreferences(): Record<string, unknown>;
      }
    ).getLastWebPreferences();
  });
  expect(preferences).toMatchObject({
    contextIsolation: true,
    sandbox: true,
    nodeIntegration: false,
    webSecurity: true,
  });
  const found = await page.evaluate(() =>
    ["require", "process", "module", "Buffer", "global", "ipcRenderer"].filter(
      (name) => name in window,
    ),
  );
  expect(found).toEqual([]);
});

test("hardening: a page is given no permission", async ({ goober }) => {
  const page = await goober.launch();
  const answers = await page.evaluate(async () => [
    await Notification.requestPermission(),
    (await navigator.permissions.query({ name: "geolocation" })).state,
    // What is on it is nobody's business, also when this test fails.
    await navigator.clipboard.readText().then(
      () => "read",
      (err: Error) => err.name,
    ),
  ]);
  expect(answers).toEqual(["denied", "denied", "NotAllowedError"]);
});

test("preload_surface: the page gets eleven functions", async ({ goober }) => {
  const page = await goober.launch();
  const keys = await page.evaluate(() => Object.keys(window.goober).sort());
  const snapshot = join(import.meta.dirname, "preload-surface.snap");
  expect(`${keys.join("\n")}\n`).toBe(await readFile(snapshot, "utf8"));
  const kinds = await page.evaluate(() =>
    Object.values(window.goober).map((value) => typeof value),
  );
  expect(new Set(kinds)).toEqual(new Set(["function"]));
});

test("preload_surface: nothing the page can reach names the socket or the token", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  const token = await readFile(join(goober.dir, "run/token"), "utf8");
  const seen = await page.evaluate(async () =>
    JSON.stringify([
      window.statuses,
      await window.goober.invoke("engine.ping"),
      document.documentElement.outerHTML,
      Object.entries(localStorage),
      performance.getEntries().map((entry) => entry.name),
    ]),
  );
  for (const secret of [token, goober.dir, "engine.sock"])
    expect(seen).not.toContain(secret);
});

/** Keep what would go to the browser, and return a way to read it. */
async function catchOpened(goober: Goober): Promise<() => Promise<string[]>> {
  await goober.app.evaluate(({ shell }) => {
    const opened: string[] = [];
    Object.assign(globalThis, { opened });
    shell.openExternal = async (url) => void opened.push(url);
  });
  return () =>
    goober.app.evaluate(
      () => (globalThis as unknown as { opened: string[] }).opened,
    );
}

/** Put links into the page that a person can click. */
const addLinks = (page: Page, links: Record<string, string>) =>
  page.evaluate((links) => {
    for (const [id, href] of Object.entries(links)) {
      const link = Object.assign(document.createElement("a"), { id, href });
      link.textContent = id;
      document.querySelector("main")?.append(link);
    }
  }, links);

test("navigation: a link opens in the browser when the user clicks it", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  const opened = await catchOpened(goober);
  await addLinks(page, {
    good: "https://example.com/click",
    key: "https://example.com/key",
    plain: "http://example.com/",
    file: "file:///etc/hosts",
    script: "javascript:void(document.title='x')",
  });
  await page.locator("#good").click();
  await expect.poll(opened).toEqual(["https://example.com/click"]);
  await page.locator("#key").focus();
  await page.keyboard.press("Enter");
  await expect
    .poll(opened)
    .toEqual(["https://example.com/click", "https://example.com/key"]);
  for (const id of ["#plain", "#file", "#script"])
    await page.locator(id).click();
  expect(page.url()).toBe(`${ORIGIN}/index.html`);
  expect(await page.evaluate(() => document.title)).toBe("Goober");
  expect(await opened()).toHaveLength(2);
  expect(goober.app.windows()).toHaveLength(1);
});

test("navigation: a page cannot pretend to be the user", async ({ goober }) => {
  const page = await goober.launch();
  await goober.connected();
  const opened = await catchOpened(goober);
  await addLinks(page, { bait: "https://example.com/?secret" });
  // Until Home knows what to begin with it has another heading.
  await expect(page.locator("h1")).toHaveText("What are you working on?");
  // Its best chance is right after the user has really clicked something. Then
  // it does all it can think of.
  await page.evaluate(() => {
    const done: string[] = [];
    Object.assign(window, { done });
    document.querySelector("h1")?.addEventListener("click", () => {
      const bait = document.querySelector("#bait") as HTMLAnchorElement;
      const real = { bubbles: true, composed: true, cancelable: true };
      bait.click();
      bait.dispatchEvent(new MouseEvent("click", real));
      bait.dispatchEvent(new PointerEvent("auxclick", { ...real, button: 1 }));
      bait.focus();
      bait.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
      );
      window.open(bait.href);
      window.open(bait.href, "_blank", "noopener");
      done.push(String(navigator.userActivation.isActive));
    });
  });
  await page.locator("h1").click();
  const done = await page.evaluate(
    () => (window as unknown as { done: string[] }).done,
  );
  // So it was not the missing click that stopped it.
  expect(done).toEqual(["true"]);
  // An event that cannot be cancelled makes Chromium follow the link, which
  // leads nowhere and ends in the app again.
  await page.evaluate(() =>
    document
      .querySelector("#bait")
      ?.dispatchEvent(new MouseEvent("click", { bubbles: true })),
  );
  await expect.poll(() => inPage(goober, "'done' in window")).toBe(false);
  await goober.connected();
  expect(await opened()).toEqual([]);
});

test("navigation: the page stays, whatever a script tries", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  const opened = await catchOpened(goober);
  const refused = await page.evaluate(() =>
    [
      "https://example.com",
      "javascript:alert(1)",
      "file:///etc/hosts",
      "http://example.com",
      "app://goober/index.html",
    ].map((url) => window.open(url)),
  );
  expect(refused).toEqual([null, null, null, null, null]);
  await page.evaluate(() => {
    window.location.href = "file:///etc/hosts";
  });
  await page.evaluate(() => {
    window.location.href = "/fonts/figtree/OFL.txt";
  });
  expect(await opened()).toEqual([]);
  expect(page.url()).toBe(`${ORIGIN}/index.html`);
  expect(await page.evaluate(() => document.title)).toBe("Goober");
  expect(goober.app.windows()).toHaveLength(1);
  // A link that was refused leaves everything as it was. Asked in this way
  // because Playwright still waits for the page that was refused.
  const last = await page.evaluate(() => window.statuses.at(-1)?.state);
  expect(last).toBe("connected");
  const answer = await page.evaluate(() => window.goober.invoke("engine.ping"));
  expect(answer).toEqual({ result: {} });
});

test("navigation: a page that leaves by itself ends up in the app again", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.app.evaluate(({ BrowserWindow, shell }) => {
    const seen: string[] = [];
    Object.assign(globalThis, { seen });
    shell.openExternal = async (url) => void seen.push(`browser ${url}`);
    const contents = BrowserWindow.getAllWindows()[0]?.webContents;
    contents?.on("did-navigate", (_event, url) => seen.push(url));
  });
  await page.evaluate(() => {
    window.location.href = "https://example.com/?secret";
  });
  const seen = () =>
    goober.app.evaluate(
      () => (globalThis as unknown as { seen: string[] }).seen,
    );
  await expect.poll(seen).toContain(`${ORIGIN}/index.html`);
  expect(await seen()).not.toContain("https://example.com/?secret");
  await goober.connected();
});

test("navigation: a page saves no file", async ({ goober }) => {
  const page = await goober.launch();
  await goober.app.evaluate(({ session }) => {
    const ended: string[] = [];
    Object.assign(globalThis, { ended });
    // Comes after the app has had its say.
    session
      .fromPartition("goober")
      .on("will-download", (event) =>
        ended.push(event.defaultPrevented ? "refused" : "saved"),
      );
  });
  await page.evaluate(() => {
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob(["x"]));
    link.download = "x.txt";
    link.click();
  });
  await expect
    .poll(() =>
      goober.app.evaluate(
        () => (globalThis as unknown as { ended: string[] }).ended,
      ),
    )
    .toEqual(["refused"]);
});

for (const signal of ["SIGKILL", "SIGTERM"] as const)
  test(`reconnect: no event is lost when the engine goes with ${signal}`, async ({
    goober,
  }) => {
    const page = await goober.launch();
    await goober.connected();
    await page.evaluate(() => {
      const received: number[] = [];
      Object.assign(window, { received });
      window.goober.subscribe(0, (message) => {
        if (message.push === "event") received.push(message.seq);
      });
    });
    const create = async (name: string) => {
      const params = { name, agents: [], lead: null };
      const outcome = await goober.call("channel.create", params);
      expect(outcome).toHaveProperty("result");
    };
    for (let i = 0; i < 5; i++) await create(`before ${i}`);
    const old = await goober.enginePid();
    await goober.stopEngine(signal);
    // The app starts another by itself. What happens right after that can come
    // before the subscription is back.
    await expect
      .poll(async () => {
        const pid = await goober.enginePid();
        return pid !== undefined && pid !== old && (await answers(goober));
      })
      .toBe(true);
    for (let i = 0; i < 5; i++) await create(`after ${i}`);
    await goober.connected();
    await create("last");

    const list = await goober.call("channel.list");
    const { seq } = (list as { result: { seq: number } }).result;
    expect(seq).toBeGreaterThanOrEqual(11);
    const received = () =>
      page.evaluate(
        () => (window as unknown as { received: number[] }).received,
      );
    await expect.poll(async () => (await received()).length).toBe(seq);
    expect(await received()).toEqual(
      Array.from({ length: seq }, (_, i) => i + 1),
    );
    const said = await states(page);
    expect(said.slice(-2)).toEqual(["reconnecting", "connected"]);
    await expect(page.locator(".banner")).toHaveCount(0);
  });

async function answers(goober: Goober): Promise<boolean> {
  try {
    return "result" in (await goober.call("engine.ping"));
  } catch {
    return false;
  }
}

test("csp: the policy is on the page and nothing is asked of the network", async ({
  goober,
}) => {
  const page = await goober.launch();
  const asked: string[] = [];
  page.on("request", (request) => asked.push(request.url()));
  const response = await page.reload();
  expect(response?.headers()["content-security-policy"]).toBe(CSP);
  await goober.connected();
  // It does see them: the page, a script, a style sheet and a font at least.
  await expect.poll(() => asked.length).toBeGreaterThanOrEqual(4);
  await page.evaluate(() => document.fonts.ready);
  for (const url of asked) expect(url.startsWith(`${ORIGIN}/`), url).toBe(true);
});

test("csp: the policy is enforced", async ({ goober }) => {
  const page = await goober.launch();
  const broken = await page.evaluate(async () => {
    const violations: string[] = [];
    document.addEventListener("securitypolicyviolation", (event) =>
      violations.push(event.effectiveDirective),
    );
    const add = (tag: string, change: object) =>
      document.body.append(Object.assign(document.createElement(tag), change));
    add("script", { textContent: "window.ran = true" });
    add("script", { src: "https://example.com/x.js" });
    add("img", { src: "https://example.com/x.png" });
    add("iframe", { src: "https://example.com/" });
    add("base", { href: "https://example.com/" });
    await fetch("https://example.com/").catch(() => {});
    while (violations.length < 6) await new Promise((r) => setTimeout(r, 5));
    return { violations: violations.sort(), ran: "ran" in window };
  });
  expect(broken).toEqual({
    violations: [
      "base-uri",
      "connect-src",
      "frame-src",
      "img-src",
      "script-src-elem",
      "script-src-elem",
    ],
    ran: false,
  });
  // What is not part of the bundle is not there, for a page either.
  const status = await page.evaluate(
    () =>
      new Promise((resolve) => {
        const image = new Image();
        image.onload = () => resolve("loaded");
        image.onerror = () => resolve("refused");
        image.src = "/..%2f..%2fpackage.json";
      }),
  );
  expect(status).toBe("refused");
  const workers = await page.evaluate(() =>
    navigator.serviceWorker
      .register("/index.html")
      .then(() => "registered")
      .catch(() => "refused"),
  );
  expect(workers).toBe("refused");
});

test("fonts_local: every family comes from the app", async ({ goober }) => {
  const page = await goober.launch();
  const assets = join(import.meta.dirname, "../assets/fonts");
  const fonts = JSON.parse(await readFile(join(assets, "FONTS.json"), "utf8"));
  expect(fonts.map((font: { family: string }) => font.family)).toEqual([
    "Figtree",
    "JetBrains Mono",
    "Inter",
    "IBM Plex Sans",
    "Atkinson Hyperlegible Next",
    "Fira Code",
    "IBM Plex Mono",
  ]);
  for (const { files, licence_file } of fonts) {
    expect(files.length).toBeGreaterThan(0);
    for (const { file } of [...files, { file: licence_file }])
      expect((await stat(join(assets, file))).size).toBeGreaterThan(1_000);
  }
  const asked: string[] = [];
  page.on("request", (request) => {
    // The picture of the screen can still be on its way.
    if (request.resourceType() === "font") asked.push(request.url());
  });
  // A font that is broken shows as another one, and nothing else tells.
  const faces: string[] = fonts.flatMap(
    ({ family, use }: { family: string; use: string }) =>
      (use === "code" ? [400, 500] : [400, 500, 600]).map(
        (weight) => `${weight} 14px "${family}"`,
      ),
  );
  const checks = await page.evaluate(async (faces) => {
    const found = [];
    for (const face of faces) {
      const loaded = await document.fonts.load(face);
      found.push([
        loaded.map(({ status }) => status).join(),
        document.fonts.check(face),
      ]);
    }
    return found;
  }, faces);
  expect(checks).toEqual(faces.map(() => ["loaded", true]));
  // And the app uses them.
  const used = await page.evaluate(() => {
    const code = document.createElement("span");
    code.className = "code";
    document.body.append(code);
    const family = (selector: string) =>
      getComputedStyle(document.querySelector(selector) as Element).fontFamily;
    return [family("body"), family(".code")];
  });
  expect(used[0]).toMatch(/^Figtree/);
  expect(used[1]).toMatch(/^"JetBrains Mono"/);
  for (const url of asked)
    expect(url.startsWith(`${ORIGIN}/fonts/`)).toBe(true);
});

test("signs_stay_apart: the code font makes no sign of its own out of two", async ({
  goober,
}) => {
  const page = await goober.launch();
  await page.evaluate(() => {
    const box = document.createElement("dialog");
    box.innerHTML = '<input class="code" id="signs">';
    document.body.append(box);
    box.showModal();
  });
  const signs = page.locator("#signs");
  await signs.fill("a -> b != c <= d -<U+202E>");
  await signs.evaluate((it) => it.blur());
  for (const family of ["JetBrains Mono", "Fira Code"]) {
    const drawn = (joined: string) =>
      signs.evaluate(
        async (it, { family, joined }) => {
          await document.fonts.load(`400 14px "${family}"`);
          it.style.fontFamily = `"${family}"`;
          it.style.fontVariantLigatures = joined;
          await new Promise((done) =>
            requestAnimationFrame(() => requestAnimationFrame(done)),
          );
        },
        { family, joined },
      );
    await drawn("");
    const here = await signs.screenshot();
    await drawn("none");
    expect(here.equals(await signs.screenshot()), family).toBe(true);
    // The font would do it, and this test would see it.
    await drawn("normal");
    expect(here.equals(await signs.screenshot()), family).toBe(false);
  }
});

test("data_dir_guard: without a data directory the app does not start", async ({
  goober,
}) => {
  const { GOOBER_DATA_DIR: _, ...none } = goober.env();
  const started = await goober.run(none);
  expect(started.code).toBe(2);
  expect(started.stderr).toContain("data_dir_required");
  const library = join(goober.env().HOME as string, "Library/Anything");
  const live = await goober.run({ ...none, GOOBER_DATA_DIR: library });
  expect(live.code).toBe(2);
  expect(live.stderr).toContain("data_dir_is_live");
  expect(await goober.enginePid()).toBeUndefined();
});

/** What the standard palette was designed with, by the names it has here. */
const CHARCOAL = {
  ground: "#101011",
  panel: "#1a1a1c",
  card: "#212124",
  raised: "#2c2c30",
  well: "#121213",
  ink: "#f0f0f2",
  "ink-soft": "#a6a6ae",
  waiting: "#ffc65c",
  track: "#8fb8f6",
  branch: "#7d7d88",
  error: "#ff9d88",
};

test("tokens_charcoal: the standard palette, and a strip that moves", async ({
  goober,
}) => {
  const page = await goober.launch();
  const values = await page.evaluate((names) => {
    const style = getComputedStyle(document.documentElement);
    return Object.fromEntries(
      names.map((name) => [name, style.getPropertyValue(`--color-${name}`)]),
    );
  }, Object.keys(CHARCOAL));
  expect(values).toEqual(CHARCOAL);
  const attributes = await page.evaluate(() => ({
    ...document.documentElement.dataset,
  }));
  expect(attributes).toEqual({
    palette: "charcoal",
    strip: "left",
    names: "icons",
    sessionSide: "left",
    space: "compact",
  });
  const before = await frame(page);
  expect(before.strip.x).toBeLessThan(before.sidebar.x);
  expect(before.sidebar.x).toBeLessThan(before.screen.x);
  await set(page, "data-strip", "right");
  const after = await frame(page);
  expect(after.strip.x).toBeGreaterThan(after.screen.x + after.screen.width);
  const edge = after.window.width - (after.strip.x + after.strip.width);
  expect(edge).toBe(before.strip.x);
});

const set = (page: Page, name: string, value: string) =>
  page.evaluate(
    ([name, value]) =>
      document.documentElement.setAttribute(name as string, value as string),
    [name, value],
  );

async function frame(page: Page) {
  return page.evaluate(() => {
    const box = (selector: string) => {
      const { x, y, width, height } = (
        document.querySelector(selector) as Element
      ).getBoundingClientRect();
      return { x, y, width, height };
    };
    return {
      strip: box(".strip"),
      sidebar: box(".sidebar"),
      screen: box(".screen"),
      window: { width: window.innerWidth, height: window.innerHeight },
    };
  });
}

test("layout: every arrangement fits the window without overlap", async ({
  goober,
}) => {
  const page = await goober.launch();
  for (const [width, height] of [
    [1440, 900],
    [860, 600],
  ] as const) {
    await page.setViewportSize({ width, height });
    for (const strip of ["left", "right", "top", "bottom"])
      for (const side of ["left", "right"])
        for (const names of ["icons", "names"]) {
          await set(page, "data-strip", strip);
          await set(page, "data-session-side", side);
          await set(page, "data-names", names);
          const at = await frame(page);
          const name = `${width} ${strip} ${side} ${names}`;
          const boxes = [at.strip, at.sidebar, at.screen];
          for (const [i, a] of boxes.entries()) {
            expect(a.width * a.height, name).toBeGreaterThan(0);
            expect(a.x, name).toBeGreaterThanOrEqual(0);
            expect(a.x + a.width, name).toBeLessThanOrEqual(width);
            expect(a.y + a.height, name).toBeLessThanOrEqual(height);
            for (const b of boxes.slice(i + 1)) {
              const apart =
                a.x + a.width <= b.x ||
                b.x + b.width <= a.x ||
                a.y + a.height <= b.y ||
                b.y + b.height <= a.y;
              expect(apart, name).toBe(true);
            }
          }
          const sidebarFirst = at.sidebar.x < at.screen.x;
          expect(sidebarFirst, name).toBe(side === "left");
        }
  }
  // Below that there is no room for the sidebar, and the strip runs across.
  await page.setViewportSize({ width: 700, height: 600 });
  await expect(page.locator(".sidebar")).toBeHidden();
  for (const place of ["left", "right", "top", "bottom"]) {
    await set(page, "data-strip", place);
    const { strip, screen } = await frame(page);
    const [first, second] =
      place === "bottom" ? [screen, strip] : [strip, screen];
    expect(first.y + first.height, place).toBeLessThanOrEqual(second.y);
    expect(strip.width, place).toBe(screen.width);
  }
});

const FAKE_TERMINAL = join(import.meta.dirname, "fake-terminal.mjs");

const CAUSES: Record<string, RegExp> = {
  inside_terminal:
    /^Goober can't be opened from inside one of its own terminals\. Open it from Finder or a terminal outside Goober\.$/,
  no_engine: /isn't running/,
  closed: /^Goober closed the connection\. Trying again\.$/,
};

/** The message of one case is shown, and the page knows no more than its name. */
async function expectCase(page: Page, cause: Cause): Promise<void> {
  await expect(page.locator(".banner")).toHaveText(CAUSES[cause] as RegExp);
  const seen = await page.evaluate(() => window.statuses);
  expect(seen.at(-1)).toEqual({ state: "reconnecting", cause });
  const text = await page.locator(".banner").innerText();
  for (const [other, message] of Object.entries(CAUSES))
    if (other !== cause) expect(text).not.toMatch(message);
}

test.describe("refused_in_goober_terminal", () => {
  test("the app is inside a terminal of the engine", async ({ goober }) => {
    const terminal = await goober.program(
      `exec '${process.execPath}' '${FAKE_TERMINAL}' '${ELECTRON}' "$@"`,
    );
    const page = await goober.launch({ executable: terminal });
    await expectCase(page, "inside_terminal");
  });

  test("the same engine hangs up on an app outside it", async ({ goober }) => {
    // In a process of its own. The one that runs this test started the app, so
    // as an engine it would be the one whose terminal the app is in.
    const stub = spawn(process.execPath, [FAKE_TERMINAL], {
      env: goober.env(),
      stdio: ["ignore", "pipe", "inherit"],
    });
    await once(stub.stdout, "data");
    await expectCase(await goober.launch(), "closed");
    stub.kill();
    await once(stub, "exit");
  });

  test("there is no engine", async ({ goober }) => {
    // Says that another engine is starting, so none is started here.
    const engine = await goober.program("exit 75");
    await expectCase(await goober.launch({ engine }), "no_engine");
  });

  test("the engine ends the connection for another reason", async ({
    goober,
  }) => {
    const stub = await StubEngine.start(goober.dir, {
      greet: () => ({ code: "bad_hello" }),
    });
    await expectCase(await goober.launch(), "closed");
    await stub.stop();
  });
});

test("second_instance: a second app leaves and starts no engine", async ({
  goober,
}) => {
  const engine = await goober.program(
    'echo "$@" >>"$GOOBER_DATA_DIR/starts"; exec "$ENGINE" "$@"',
  );
  await goober.launch({ engine });
  await goober.connected();
  const pid = await goober.enginePid();
  const second = await goober.run(goober.env({ engine }));
  expect(second.code).toBe(0);
  expect(second.stderr).toContain("already running");
  expect(await goober.enginePid()).toBe(pid);
  expect(await readFile(join(goober.dir, "starts"), "utf8")).toBe(
    "--daemonize\n",
  );
  expect(goober.app.windows()).toHaveLength(1);
  await goober.connected();
});

test("environment: a key in the app's environment does not reach the engine", async ({
  goober,
}) => {
  // Writes down the names only.
  const engine = await goober.program(
    '/usr/bin/env | /usr/bin/cut -d= -f1 | /usr/bin/sort >"$GOOBER_DATA_DIR/names"; exec "$ENGINE" "$@"',
  );
  const env = { EXAMPLE_API_KEY: "canary", NODE_OPTIONS: "", USER: "example" };
  await goober.launch({ engine, env });
  await goober.connected();
  const names = await readFile(join(goober.dir, "names"), "utf8");
  // The last three are from the shell that wrote this.
  const shell = ["PWD", "SHLVL", "_"];
  expect(names.split("\n").filter((name) => name && !shell.includes(name)))
    // macOS adds this one to every process.
    .toEqual(
      [
        "GOOBER_DATA_DIR",
        "HOME",
        "PATH",
        "TMPDIR",
        "USER",
        ...(names.includes("__CF_USER") ? ["__CF_USER_TEXT_ENCODING"] : []),
      ].sort(),
    );
});

test("quit: the engine goes on and finishes what it was asked", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  const pid = (await goober.enginePid()) as number;
  // Nobody waits for the answer.
  await page.evaluate(() => {
    const params = { name: "asked while quitting", agents: [], lead: null };
    void window.goober.invoke("channel.create", params);
  });
  await goober.close();
  expect(isRunning(pid)).toBe(true);
  await expect
    .poll(async () => JSON.stringify(await goober.call("channel.list")))
    .toContain("asked while quitting");
  expect(await goober.enginePid()).toBe(pid);
  // The next start finds it.
  await goober.launch();
  await goober.connected();
  expect(await goober.enginePid()).toBe(pid);
});

test("window: the app goes on without one and opens another", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  await page.close();
  const opening = goober.app.waitForEvent("window");
  await goober.app.evaluate(({ app }) => void app.emit("activate"));
  goober.page = await opening;
  await goober.connected();
  const answer = await goober.page.evaluate(() =>
    window.goober.invoke("engine.ping"),
  );
  expect(answer).toEqual({ result: {} });
});

test("reload: a page that is loaded again gets its places back", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  // The page has some itself: one for all there is, and three for what can also
  // change by itself, which begin when a screen wants to know.
  const free = MAX_SUBSCRIPTIONS - 4;
  for (let round = 0; round < 3; round++) {
    const taken = await page.evaluate(
      (count) =>
        Promise.all(
          Array.from(
            { length: count },
            () =>
              new Promise((resolve) =>
                window.goober.subscribe(0, (message) => resolve(message.push)),
              ),
          ),
        ),
      free,
    );
    expect(taken).toEqual(Array(free).fill("subscribed"));
    await page.reload();
    await goober.connected();
  }
});

test("resync: a subscription ends when the engine says so", async ({
  goober,
}) => {
  const stub = await StubEngine.start(goober.dir, {
    request(client, { id }) {
      client.answer(id, { seq: 1 });
      client.push(event(1));
      client.push({ push: "resync_required" });
    },
  });
  const page = await goober.launch();
  const received = await page.evaluate(
    () =>
      new Promise<Delivery[]>((resolve) => {
        const all: Delivery[] = [];
        window.goober.subscribe(0, (message) => {
          all.push(message);
          if (message.push === "resync_required") resolve(all);
        });
      }),
  );
  expect(received.map(({ push }) => push)).toEqual([
    "subscribed",
    "event",
    "resync_required",
  ]);
  await goober.close();
  await stub.stop();
});

/**
 * The connection on which the page hears of what happens, once it asks for that.
 * The app has one of its own before, for what it tells while nobody looks at the
 * window.
 */
async function followerOf(
  stub: StubEngine,
  subscribe: () => Promise<void>,
): Promise<Client> {
  await expect.poll(() => stub.followers()).toHaveLength(1);
  const [own] = stub.followers();
  await subscribe();
  await expect.poll(() => stub.followers()).toHaveLength(2);
  return stub.followers().find((it) => it !== own) as Client;
}

test("slow_page: a page that is stuck stops the reading and then gets everything", async ({
  goober,
}) => {
  const total = 20_000;
  const text = "x".repeat(1_000);
  let sent = 0;
  const stub = await StubEngine.start(goober.dir, {
    request: (client, { id }) => client.answer(id, { seq: total }),
  });
  const page = await goober.launch();
  await goober.connected();
  const follower = await followerOf(stub, () =>
    page.evaluate(() => {
      const received: number[] = [];
      Object.assign(window, { received });
      window.goober.subscribe(0, (message) => {
        if (message.push === "event") received.push(message.seq);
      });
    }),
  );

  const renderer = await goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.webContents.getOSProcessId(),
  );
  process.kill(renderer as number, "SIGSTOP");
  try {
    const more = () => {
      while (sent < total)
        if (!follower.push(event(++sent, { text }))) {
          follower.socket.once("drain", more);
          return;
        }
    };
    more();
    // The main process is alive and would take more if it wanted to.
    let before = -1;
    for (let quiet = 0; quiet < 20; quiet = sent === before ? quiet + 1 : 0) {
      before = sent;
      await goober.app.evaluate(() => {});
    }
    expect(sent).toBeGreaterThan(0);
    expect(sent).toBeLessThan(total / 4);
  } finally {
    process.kill(renderer as number, "SIGCONT");
  }
  const received = () =>
    page.evaluate(() => (window as unknown as { received: number[] }).received);
  await expect.poll(async () => (await received()).length).toBe(total);
  expect(await received()).toEqual(
    Array.from({ length: total }, (_, i) => i + 1),
  );
  await goober.close();
  await stub.stop();
});

test("terminal_port: bytes come in, credit goes out, nonsense ends it", async ({
  goober,
}) => {
  const stub = await StubEngine.start(goober.dir, {
    request: (client, { id }) => client.answer(id, attached(1)),
  });
  const page = await goober.launch();
  await goober.connected();
  await page.evaluate(async () => {
    const received: unknown[] = [];
    const port = await new Promise<MessagePort>((resolve) => {
      window.addEventListener("message", ({ ports }) =>
        resolve(ports[0] as MessagePort),
      );
      window.goober.terminalPort("t", 5);
    });
    port.onmessage = ({ data }) =>
      received.push(data instanceof Uint8Array ? [...data] : data);
    Object.assign(window, { received, port });
    port.postMessage(1_000);
  });
  const received = () =>
    page.evaluate(
      () => (window as unknown as { received: unknown[] }).received,
    );
  const view = () =>
    stub
      .on("control")[0]
      ?.requests.map(({ params }) => (params as { view?: number }).view)
      .find((view) => view !== undefined) as number;
  await expect
    .poll(() => stub.on("stream")[0]?.credits)
    .toEqual([[view(), 1_000]]);
  stub.on("stream")[0]?.output(view(), Buffer.from([27, 0, 255]));
  const start = [{ attached: attached(1) }, [27, 0, 255]];
  await expect.poll(received).toEqual(start);
  await page.evaluate(() =>
    (window as unknown as { port: MessagePort }).port.postMessage("ls\n"),
  );
  await expect.poll(received).toEqual([
    ...start,
    {
      ended: "refused",
      error: expect.objectContaining({ code: "bad_request" }),
    },
  ]);
  await goober.close();
  await stub.stop();
});

/** End the process of the page, as a crash does. */
async function crash(goober: Goober): Promise<void> {
  const pid = await goober.app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows()[0]?.webContents.getOSProcessId(),
  );
  process.kill(pid as number, "SIGKILL");
  await expect.poll(() => isRunning(pid as number)).toBe(false);
}

/** Ask the page directly. Playwright gives up on one that has crashed. */
const inPage = (goober: Goober, code: string): Promise<unknown> =>
  goober.app.evaluate(async ({ BrowserWindow }, code) => {
    const contents = BrowserWindow.getAllWindows()[0]?.webContents;
    if (!contents || contents.isCrashed() || contents.isLoading()) return;
    return contents.executeJavaScript(code).catch(() => undefined);
  }, code);

test("crash: the page is loaded again once, and then there is a button", async ({
  goober,
}) => {
  const stub = await StubEngine.start(goober.dir, {
    request(client, { id, method }) {
      client.answer(id, method === "terminal.attach" ? attached() : { seq: 0 });
    },
  });
  const page = await goober.launch();
  await goober.connected();
  const follower = await followerOf(stub, () =>
    page.evaluate(() => {
      window.goober.subscribe(0, () => {});
      window.goober.terminalPort("t", 1_000);
    }),
  );
  const asked = (method: string) =>
    stub
      .on("control")
      .flatMap(({ requests }) => requests)
      .filter((request) => request.method === method);
  await expect.poll(() => asked("terminal.attach")).toHaveLength(1);

  const address = () => inPage(goober, "location.href");
  const connection = () =>
    inPage(goober, "document.querySelector('.connection')?.textContent");
  await crash(goober);
  // What the old page had is let go of, in the app and in the engine.
  await expect.poll(() => follower.socket.destroyed).toBe(true);
  await expect.poll(() => asked("terminal.detach")).toHaveLength(1);
  await expect.poll(address).toBe(`${ORIGIN}/index.html`);
  await expect.poll(connection).toBe("Connected");
  // The connection to the engine is the app's, and did not notice.
  expect(stub.on("stream")).toHaveLength(1);

  await crash(goober);
  await expect.poll(address).toBe(`${ORIGIN}/crashed.html`);
  expect(
    await inPage(goober, "document.querySelector('.button').innerText"),
  ).toBe("Reload");
  await inPage(goober, "document.querySelector('.button').click()");
  await expect.poll(address).toBe(`${ORIGIN}/index.html`);
  await expect.poll(connection).toBe("Connected");

  // Once more, and the plain page itself: nothing is loaded over and over.
  await crash(goober);
  await expect.poll(address).toBe(`${ORIGIN}/crashed.html`);
  await crash(goober);
  for (let i = 0; i < 20; i++) expect(await address()).toBeUndefined();
  await goober.close();
  await stub.stop();
});

const axe = createRequire(import.meta.url).resolve("axe-core/axe.min.js");

async function violations(page: Page): Promise<unknown[]> {
  return page.evaluate(async () => {
    const { axe } = window as unknown as {
      axe: {
        run(): Promise<{ violations: { id: string; nodes: unknown[] }[] }>;
      };
    };
    const { violations } = await axe.run();
    return violations.map(({ id, nodes }) => [id, JSON.stringify(nodes)]);
  });
}

test("a11y: no violation with the strip on either side, connected or not", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.connected();
  // Nothing is drawn before it is known what there is, and no heading either.
  await expect(page.locator(".home-coming")).toHaveCount(0);
  await page.evaluate(await readFile(axe, "utf8"));
  for (const strip of ["left", "right"])
    for (const names of ["icons", "names"]) {
      await set(page, "data-strip", strip);
      await set(page, "data-names", names);
      expect(await violations(page), `${strip} ${names}`).toEqual([]);
    }
  await goober.close();

  await goober.stopEngine();
  const engine = await goober.program("exit 75");
  const down = await goober.launch({ engine });
  await expect(down.locator(".banner")).toBeVisible();
  await down.evaluate(await readFile(axe, "utf8"));
  for (const strip of ["left", "right"]) {
    await set(down, "data-strip", strip);
    expect(await violations(down), strip).toEqual([]);
  }
  // Told to a screen reader by the element that was there from the start.
  await expect(down.locator(".banner-place[role=status]")).toHaveText(
    CAUSES.no_engine as RegExp,
  );
});

test("a11y: no violation on the page that is shown after a crash", async ({
  goober,
}) => {
  const page = await goober.launch();
  await goober.app.evaluate(
    ({ BrowserWindow }, url) =>
      BrowserWindow.getAllWindows()[0]?.webContents.loadURL(url),
    `${ORIGIN}/crashed.html`,
  );
  await expect(page.getByRole("heading")).toBeVisible();
  await page.evaluate(await readFile(axe, "utf8"));
  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await goober.connected();
});

test("keyboard: Tab follows what is seen, and the focus can be seen", async ({
  goober,
}) => {
  const page = await goober.launch();
  // By then the stored look is there, and won't undo what is set below.
  await expect(page.locator(".first-steps")).toBeVisible();
  await page.evaluate(() => {
    for (const place of [".sidebar-inside", ".screen"]) {
      const link = document.createElement("a");
      link.href = "#/home";
      link.textContent = place;
      document.querySelector(place)?.append(link);
    }
  });
  const order = async () => {
    // Start at the top, and not where the last round ended.
    await page.evaluate(() => {
      const top = document.createElement("button");
      document.body.prepend(top);
      top.focus();
    });
    // One thing in each part of the frame. What else is there belongs to the
    // screens, and has tests of its own.
    const parts = ["Home", ".sidebar-inside", ".screen"];
    const seen: string[] = [];
    for (let i = 0; i < 50 && seen.length < parts.length; i++) {
      await page.keyboard.press("Tab");
      const [name, outline] = await page.evaluate(() => {
        const at = document.activeElement as Element;
        // The frame around the message box shows it for the box.
        const { outlineStyle, outlineWidth, outlineColor } = getComputedStyle(
          (at.matches("textarea") && at.closest(".home-card")) || at,
        );
        return [
          at.textContent as string,
          `${outlineStyle} ${outlineWidth} ${outlineColor}`,
        ];
      });
      await page.evaluate(() =>
        document.querySelector("body > button")?.remove(),
      );
      if (parts.includes(name as string)) seen.push(name as string);
      expect(outline).toBe("solid 2px rgb(143, 184, 246)");
    }
    return seen;
  };
  expect(await order()).toEqual(["Home", ".sidebar-inside", ".screen"]);
  await set(page, "data-strip", "right");
  expect(await order()).toEqual([".sidebar-inside", ".screen", "Home"]);
  await set(page, "data-session-side", "right");
  expect(await order()).toEqual([".screen", ".sidebar-inside", "Home"]);
});

test("reduced_motion: nothing takes time when the system asks for that", async ({
  goober,
}) => {
  const page = await goober.launch();
  const duration = () =>
    page
      .locator(".strip-item")
      .first()
      .evaluate((item) => getComputedStyle(item).transitionDuration);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  expect(await duration()).toBe("0.12s");
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await duration()).toBe("0s");
  expect(await page.evaluate(() => document.getAnimations().length)).toBe(0);
});
