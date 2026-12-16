import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { _electron as electron, type Page } from "@playwright/test";
import { CONNECTIONS, CSP } from "../src/main/bundle.ts";
import { RESOLVE_NOTHING } from "../src/main/hardening.ts";
import { ELECTRON, expect, test } from "./goober.ts";
import {
  ALL,
  Outside,
  readNetworkLog,
  WAYS_OUT,
  type WayOut,
} from "./leaks.ts";

const LEVELS = join(import.meta.dirname, "../dist/e2e/levels.cjs");

/**
 * How long to look out for something that must not come. A machine that is too
 * slow for it sees less, and never something that is not there.
 */
const QUIET = 3_000;

async function tryAll(page: Page, outside: Outside): Promise<void> {
  for (const way of ALL) {
    const target = outside.targets.get(way);
    if (target === undefined) throw new Error(way);
    // Being refused on the spot is as good as being ignored.
    await page.evaluate(WAYS_OUT[way], target).catch(() => {});
  }
}

const log = (dir: string) => join(dir, "network.json");
const switches = (dir: string) => [
  `--log-net-log=${log(dir)}`,
  "--net-log-capture-mode=Everything",
];

test("leak: nothing leaves the app, and no name is looked up", async ({
  goober,
}) => {
  const outside = await Outside.listen();
  const page = await goober.launch({ switches: switches(goober.dir) });
  await goober.connected();
  await tryAll(page, outside);
  await sleep(QUIET);
  expect(outside.heard()).toEqual([]);

  // A frame of the page's own making has a fresh set of everything. Chromium
  // ends the page when one of these asks for the network.
  const target = outside.targets.get("webrtc, udp to a number");
  await page
    .evaluate((udp) => {
      const frame = document.createElement("iframe");
      document.body.append(frame);
      const inner = frame.contentWindow as Window & typeof globalThis;
      const connection = new inner.RTCPeerConnection({
        iceServers: [{ urls: `stun:127.0.0.1:${udp}` }],
      });
      connection.createDataChannel("x");
      void connection.setLocalDescription();
    }, target?.udp)
    .catch(() => {});
  await sleep(QUIET);
  expect(outside.heard()).toEqual([]);

  await goober.close();
  // From the start of the app to its end, whoever asked.
  const { events, names, addresses } = await readNetworkLog(log(goober.dir));
  expect(events).toBeGreaterThan(0);
  expect([...names]).toEqual([]);
  expect([...addresses]).toEqual([]);
  outside.close();
});

test("leak: the app has every level on", async ({ goober }) => {
  const page = await goober.launch();
  const response = await page.reload();
  expect(response?.headers()).toMatchObject({
    "content-security-policy": CSP,
    "connection-allowlist": CONNECTIONS,
  });
  const found = await goober.app.evaluate(
    async ({ app, BrowserWindow, session }) => ({
      names: app.commandLine.getSwitchValue("host-resolver-rules"),
      webrtc:
        BrowserWindow.getAllWindows()[0]?.webContents.getWebRTCIPHandlingPolicy(),
      // Answered without asking anybody, if it were answered at all.
      resolved: await session
        .fromPartition("goober")
        .resolveHost("x.localhost")
        .then(
          () => "found",
          () => "not found",
        ),
    }),
  );
  expect(found).toEqual({
    names: RESOLVE_NOTHING,
    webrtc: "disable_non_proxied_udp",
    resolved: "not found",
  });
});

const WEBRTC_UDP: WayOut[] = [
  "webrtc, udp to a number",
  "webrtc, udp to a name",
  "webrtc, udp to a peer",
];
const WEBRTC_TCP: WayOut[] = [
  "webrtc, tcp to a number",
  "webrtc, tcp to a name",
  "webrtc, tcp to a peer",
];
const WEBRTC = [...WEBRTC_UDP, ...WEBRTC_TCP];

/**
 * What each level leaves open when it is the only one. When this changes, a new
 * version of Chromium has changed it: look whether every way out still has two
 * levels in front of it.
 */
const LEFT_OPEN: Record<string, WayOut[]> = {
  // Without any, all of them work. Otherwise this would prove nothing.
  none: ALL,
  policy: [...WEBRTC, "looking up a name"],
  requests: [
    ...WEBRTC,
    "webtransport",
    "looking up a name",
    "signing in with another site",
  ],
  connections: [],
  names: ["webrtc, udp to a number", "webrtc, udp to a peer"],
  webrtc: ALL.filter((way) => !WEBRTC_UDP.includes(way) && way !== "a frame"),
};

for (const [level, open] of Object.entries(LEFT_OPEN))
  test(`leak_levels: ${level} alone`, async ({ goober }) => {
    const outside = await Outside.listen();
    const app = await electron.launch({
      executablePath: ELECTRON,
      args: [LEVELS, ...switches(goober.dir)],
      env: { ...goober.env(), LEVELS: level },
    });
    try {
      const page = await app.firstWindow();
      await page.waitForURL("app://goober/index.html");
      await tryAll(page, outside);
      // All but the one that shows only in the log.
      const arrive = open.filter((way) => way !== "looking up a name");
      await expect
        .poll(() => arrive.filter((way) => !outside.heard().includes(way)))
        .toEqual([]);
      await sleep(QUIET);
    } finally {
      await app.close();
    }
    const left = outside.leaked(await readNetworkLog(log(goober.dir)));
    expect(left).toEqual(ALL.filter((way) => open.includes(way)));
    outside.close();
  });

test("leak_levels: every way out has two levels in front of it", () => {
  for (const way of ALL) {
    const closed = Object.values(LEFT_OPEN).filter((o) => !o.includes(way));
    expect(closed.length, way).toBeGreaterThanOrEqual(2);
  }
});
