import { expect, test, vi } from "vitest";
import { parseRoute } from "../shell/routes.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { addressOfKept, placeToKeep } = await import("./last-place.ts");

const kept = (hash: string) => placeToKeep(parseRoute(hash));

test("a place is a screen, or a thing and its id", () => {
  for (const [hash, place] of [
    ["", "home"],
    ["#/home", "home"],
    ["#/home/limits/projects/session/s1", "home"],
    ["#/projects", "projects"],
    ["#/projects/channel/c1", "channel/c1"],
    ["#/projects/project/p1/settings", "project/p1"],
    ["#/projects/session/s1/thread/t1", "session/s1"],
    ["#/projects/session/s1/threads", "session/s1"],
    ["#/agents", "agents"],
    ["#/agents/a1/model", "agent/a1"],
    ["#/settings/keys/keys.openai/home", "settings"],
  ] as const)
    expect(kept(hash), hash).toBe(place);
});

test("a form is no place to come back to", () => {
  for (const hash of [
    "#/projects/new-channel",
    "#/projects/new-project/c1",
    "#/projects/new-session",
    "#/agents/new/projects/channel/c1",
    "#/projects/session",
    "#/terminals/p1",
    "#/elsewhere",
  ])
    expect(kept(hash), hash).toBeUndefined();
});

test("what is gone or in the Trash is not opened", () => {
  const project = (state: string, name: unknown = { text: "shop" }) => ({
    name,
    workspace: { state },
  });
  const things = {
    agents: new Map([["a1", {}]]),
    channels: new Map([
      ["c1", { name: { text: "Work" } }],
      ["c2", { name: "purged" }],
    ]),
    projects: new Map([
      ["p1", project("ready")],
      ["p2", project("trashed")],
      ["p3", project("ready", "purged")],
    ]),
    sessions: new Map([
      ["s1", { project_id: "p1" }],
      ["s2", { project_id: "p2" }],
    ]),
  } as unknown as Parameters<typeof addressOfKept>[1];
  for (const [place, address] of [
    ["settings", "#/settings"],
    ["agent/a1", "#/agents/a1"],
    ["agent/a2", undefined],
    ["channel/c1", "#/projects/channel/c1"],
    ["channel/c2", undefined],
    ["project/p1", "#/projects/project/p1"],
    ["project/p2", undefined],
    ["project/p3", undefined],
    ["session/s1", "#/projects/session/s1"],
    ["session/s2", undefined],
    ["session/s3", undefined],
    ["window/w1", undefined],
  ] as const)
    expect(addressOfKept(place, things), place).toBe(address);
});
