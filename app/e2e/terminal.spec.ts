// A real shell in the real engine, seen through the app. Its user has a home
// folder of their own whose start-up files are empty, so nobody's own are run.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { Method, Outcome, Terminal, Versioned } from "@goober/protocol";
import type { Page } from "@playwright/test";
import { EngineClient } from "../../scripts/lib/engine-client.ts";
import { Connection } from "../src/main/engine/connection.ts";
import { readRunDir } from "../src/main/engine/run-dir.ts";
import type { TerminalMessage } from "../src/preload/api.ts";
import { expect, type Goober, isRunning, test } from "./goober.ts";

/** What a view in the page has got so far. */
interface Seen {
  size: [number, number] | undefined;
  /** The screen as it was, and everything that came after. */
  snapshot: string;
  live: string;
  liveBytes: number;
  end: unknown;
}

declare global {
  interface Window {
    views: { seen: Seen; port: MessagePort }[];
  }
}

const SHELL = "/bin/zsh";

async function start(goober: Goober): Promise<Page> {
  // The one for where programs are is there already: see PROGRAMS in goober.ts.
  for (const name of [".zshenv", ".zshrc", ".zlogin", ".zlogout"])
    await writeFile(join(goober.dir, "home", name), "");
  return launch(goober);
}

async function launch(goober: Goober): Promise<Page> {
  const page = await goober.launch({ env: { SHELL } });
  await goober.connected();
  return page;
}

async function call<T>(
  page: Page,
  method: Method,
  params: object = {},
): Promise<T> {
  const outcome: Outcome = await page.evaluate(
    ([method, params]) => window.goober.invoke(method, params),
    [method, params] as const,
  );
  if ("error" in outcome) throw new Error(`${method}: ${outcome.error.code}`);
  return outcome.result as T;
}

const spawn = async (page: Page): Promise<string> => {
  const params = { cols: 80, rows: 24 };
  const made = await call<Versioned<Terminal>>(page, "terminal.spawn", params);
  return made.value.id;
};

const type = (page: Page, id: string, data: string) =>
  call(page, "terminal.input", { id, data });

/**
 * Look at a terminal the way an emulator does, and grant what was used up
 * unless `grant` is false. Returns which view of the page it is.
 */
const look = (page: Page, id: string, credit = 100_000, grant = true) =>
  page.evaluate(
    ([id, credit, grant]) =>
      new Promise<number>((resolve) => {
        window.views ??= [];
        const seen: Seen = {
          size: undefined,
          snapshot: "",
          live: "",
          liveBytes: 0,
          end: undefined,
        };
        const decoder = new TextDecoder("latin1");
        let snapshot = 0;
        const receive = ({ data }: MessageEvent<TerminalMessage>) => {
          if (data instanceof Uint8Array) {
            const free = data.subarray(0, snapshot);
            const live = data.subarray(snapshot);
            snapshot -= free.length;
            seen.snapshot += decoder.decode(free);
            seen.live += decoder.decode(live);
            seen.liveBytes += live.length;
            if (grant && live.length > 0) port?.postMessage(live.length);
          } else if ("attached" in data) {
            const { cols, rows, snapshot_bytes } = data.attached;
            seen.size = [cols, rows];
            snapshot = snapshot_bytes;
          } else seen.end = data;
        };
        let port: MessagePort | undefined;
        window.addEventListener(
          "message",
          ({ ports }) => {
            port = ports[0] as MessagePort;
            port.onmessage = receive;
            resolve(window.views.push({ seen, port }) - 1);
          },
          { once: true },
        );
        window.goober.terminalPort(id, credit);
      }),
    [id, credit, grant] as const,
  );

const seen = (page: Page, view: number): Promise<Seen> =>
  page.evaluate((view) => window.views[view]?.seen as Seen, view);

const output = async (page: Page, view: number) =>
  (await seen(page, view)).live;

/**
 * The same, once the engine has taken the view. What a program answers before
 * that is part of the snapshot, and not of the output after it.
 */
async function follow(page: Page, id: string): Promise<number> {
  const view = await look(page, id);
  await expect.poll(async () => (await seen(page, view)).size).toBeDefined();
  return view;
}

/** The screen, once the shell has stopped changing it. */
async function screen(page: Page, id: string): Promise<Seen> {
  const now = async () => {
    const view = await look(page, id);
    await expect
      .poll(async () => (await seen(page, view)).snapshot)
      .not.toBe("");
    const result = await seen(page, view);
    await page.evaluate((view) => window.views[view]?.port.close(), view);
    return result;
  };
  let last = await now();
  await expect
    .poll(async () => {
      const before = last.snapshot;
      last = await now();
      return last.snapshot === before;
    })
    .toBe(true);
  return last;
}

test("terminal: type, read and resize, and find it again after a restart of the app", async ({
  goober,
}) => {
  let page = await start(goober);
  const id = await spawn(page);
  const view = await look(page, id);
  await expect
    .poll(async () => (await seen(page, view)).size)
    .toEqual([80, 24]);
  await type(page, id, 'echo "got $((40 + 2))"\r');
  await expect.poll(() => output(page, view)).toContain("got 42");
  // This is the temporary home, and nobody's own.
  await type(page, id, 'echo "home=$HOME"\r');
  await expect
    .poll(() => output(page, view))
    .toContain(`home=${join(goober.dir, "home")}`);

  await call(page, "terminal.resize", { id, cols: 100, rows: 30 });
  await type(page, id, 'echo "size $(stty size)"\r');
  await expect.poll(() => output(page, view)).toContain("size 30 100");

  const before = await screen(page, id);
  expect(before.size).toEqual([100, 30]);
  expect(before.snapshot).toContain("got 42");
  expect(before.snapshot).toContain("size 30 100");
  const engine = await goober.enginePid();

  await goober.close();
  page = await launch(goober);
  expect(await goober.enginePid()).toBe(engine);
  const found = await call<{ items: Terminal[] }>(page, "terminal.list");
  expect(found.items).toMatchObject([{ id, state: "running" }]);
  const after = await screen(page, id);
  expect(after.size).toEqual(before.size);
  expect(after.snapshot).toBe(before.snapshot);

  // And it goes on, in the same shell.
  const again = await follow(page, id);
  await type(page, id, 'echo "still $((40 + 3))"\r');
  await expect.poll(() => output(page, again)).toContain("still 43");
  expect((await seen(page, again)).snapshot).toContain("got 42");
  await type(page, id, "exit 7\r");
  await expect
    .poll(async () => (await seen(page, again)).end)
    .toEqual({ ended: "finished" });
  const ended = await call<Versioned<Terminal>>(page, "terminal.get", { id });
  expect(ended.value).toMatchObject({ state: "exited", exit_code: 7 });
});

test("terminal: an engine that is killed takes its terminals with it", async ({
  goober,
}) => {
  const page = await start(goober);
  const id = await spawn(page);
  const view = await follow(page, id);
  await type(page, id, 'echo "pid=$$."\r');
  await expect.poll(() => output(page, view)).toMatch(/pid=\d+\./);
  const pid = Number(/pid=(\d+)\./.exec(await output(page, view))?.[1]);
  expect(isRunning(pid)).toBe(true);

  await goober.stopEngine("SIGKILL");
  await expect
    .poll(async () => (await seen(page, view)).end)
    .toEqual({ ended: "lost" });
  const last = await seen(page, view);
  await expect.poll(() => isRunning(pid)).toBe(false);
  await expect
    .poll(() => page.evaluate(() => window.statuses.at(-1)?.state))
    .toBe("connected");

  const lost = await call<Versioned<Terminal>>(page, "terminal.get", { id });
  expect(lost.value.state).toBe("lost");
  const none = await look(page, id);
  await expect
    .poll(async () => (await seen(page, none)).end)
    .toMatchObject({ ended: "refused", error: { code: "terminal_not_found" } });

  // The new engine has new terminals, and the old view gets nothing of them.
  const next = await spawn(page);
  const fresh = await follow(page, next);
  await type(page, next, 'echo "new $((40 + 4))"\r');
  await expect.poll(() => output(page, fresh)).toContain("new 44");
  expect(await seen(page, view)).toEqual(last);
});

test("stream_binding_sent: without a binding of its own nobody sees what a terminal prints", async ({
  goober,
}) => {
  const page = await start(goober);
  const id = await spawn(page);
  const view = await follow(page, id);
  await type(page, id, 'echo "shown $((40 + 5))"\r');
  // The app gets output, so it has sent the one that it was given.
  await expect.poll(() => output(page, view)).toContain("shown 45");

  const address = await readRunDir(goober.dir);
  if (address === undefined) throw new Error("there is no engine");
  const open = async (binding: string) => {
    const purpose = { channel: "stream", binding } as const;
    const stream = await Connection.open(address, purpose, 60_000);
    stream.destroy();
    return "open";
  };
  const refused = { code: "stream_not_bound" };
  await expect(open("")).rejects.toMatchObject(refused);
  await expect(open("0".repeat(64))).rejects.toMatchObject(refused);
  // One is good for one attempt, and only while whoever asked is there.
  const other = await EngineClient.connect(goober.dir);
  const bind = async () =>
    String((await other.call("terminal.bind_stream")).binding);
  const binding = await bind();
  expect(await open(binding)).toBe("open");
  await expect(open(binding)).rejects.toMatchObject(refused);
  const late = await bind();
  other.close();
  await expect
    .poll(() => open(late).catch(({ code }) => code))
    .toBe("stream_not_bound");
  // A page cannot get one at all.
  const asked = await page.evaluate(() =>
    window.goober.invoke("terminal.bind_stream", {}),
  );
  expect(asked).toMatchObject({ error: { code: "bad_request" } });
});

test("terminal: the engine keeps to the credit, and the program waits for more", async ({
  goober,
}) => {
  const page = await start(goober);
  const id = await spawn(page);
  const free = await look(page, id);
  const view = await look(page, id, 500, false);
  await expect.poll(async () => (await seen(page, view)).size).toBeDefined();
  // Far more than the engine and the system keep for a view.
  await type(page, id, "seq 1 1000000; echo counted\r");
  await expect.poll(async () => (await seen(page, view)).liveBytes).toBe(500);
  const granted = 20_000;
  await page.evaluate(
    ([view, granted]) => window.views[view]?.port.postMessage(granted),
    [view, granted] as const,
  );
  await expect
    .poll(async () => (await seen(page, view)).liveBytes)
    .toBe(500 + granted);
  expect(await output(page, free)).not.toContain("\ncounted");
  // Closing the port lets go of the program, so the other view sees the end.
  await page.evaluate((view) => window.views[view]?.port.close(), view);
  await expect.poll(() => output(page, free)).toContain("\ncounted");
  expect((await seen(page, view)).liveBytes).toBe(500 + granted);
});
