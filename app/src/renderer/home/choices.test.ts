import type { ChatChannel, Project, Session } from "@goober/protocol";
import { describe, expect, test } from "vitest";
import type { AgentEntry } from "../nav/data/workspace.ts";
import {
  leadOf,
  offeredAgents,
  offeredProjects,
  usualAgents,
  usualProject,
} from "./choices.ts";

const byId = <T extends { id: string }>(...things: Partial<T>[]) =>
  new Map(things.map((thing) => [thing.id as string, thing as T]));
const ids = (all: readonly { id: string }[]) => all.map(({ id }) => id);

const channels = byId<ChatChannel>(
  { id: "c1", archived: false, agents: ["finch", "wren"], lead: "wren" },
  { id: "c2", archived: true, agents: [], lead: null },
);
const projects = byId<Project>(
  { id: "p1", channel_id: "c1", state: "open", agents: ["ivy"] },
  { id: "p2", channel_id: "c1", state: "open", agents: [] },
  { id: "p3", channel_id: "c1", state: "closed", agents: [] },
  { id: "p4", channel_id: "c2", state: "open", agents: [] },
);
const agents = byId<AgentEntry>(
  { id: "margo", archived: false },
  { id: "finch", archived: false },
  { id: "otis", archived: true },
  { id: "wren", archived: false },
  { id: "ivy", archived: false },
);
const [channel, project] = [channels.get("c1"), projects.get("p1")];

describe("the project", () => {
  test("is an open one in a channel that is there", () => {
    expect(ids(offeredProjects(projects, channels, undefined))).toEqual([
      "p1",
      "p2",
    ]);
    // Whoever comes from it means it. A closed one takes no session.
    expect(ids(offeredProjects(projects, channels, "p4"))).toContain("p4");
    expect(ids(offeredProjects(projects, channels, "p3"))).toEqual([
      "p1",
      "p2",
    ]);
  });

  test("is the one of the newest session, or the first", () => {
    const offered = offeredProjects(projects, channels, undefined);
    expect(usualProject(offered, byId<Session>())?.id).toBe("p1");
    const sessions = byId<Session>(
      { id: "s1", project_id: "p2", created_at: 2 },
      { id: "s2", project_id: "p1", created_at: 1 },
      { id: "s3", project_id: "p3", created_at: 3 },
    );
    expect(usualProject(offered, sessions)?.id).toBe("p2");
    expect(usualProject([], sessions)).toBeUndefined();
  });
});

describe("the agents", () => {
  const offered = offeredAgents(agents, channel, project);

  test("are all who are there, and first those who belong here", () => {
    expect(ids(offered)).toEqual(["wren", "finch", "ivy", "margo"]);
    expect(ids(offeredAgents(agents, undefined, undefined))).toEqual([
      "margo",
      "finch",
      "wren",
      "ivy",
    ]);
  });

  test("are who took part last in this project", () => {
    const sessions = byId<Session>(
      { id: "s1", project_id: "p1", created_at: 1, agents: ["margo"] },
      { id: "s2", project_id: "p1", created_at: 2, agents: ["ivy", "wren"] },
      { id: "s3", project_id: "p2", created_at: 3, agents: ["finch"] },
    );
    const usual = usualAgents(offered, sessions, channel, project);
    expect(usual).toEqual(["wren", "ivy"]);
  });

  test("are otherwise those of the channel and the project", () => {
    const usual = (...sessions: Partial<Session>[]) =>
      usualAgents(offered, byId<Session>(...sessions), channel, project);
    expect(usual()).toEqual(["wren", "finch", "ivy"]);
    // Whoever took part last is archived now.
    const last = { id: "s1", project_id: "p1", agents: ["otis"] };
    expect(usual(last)).toEqual(["wren", "finch", "ivy"]);
  });

  test("are otherwise who took part last anywhere, or the first there is", () => {
    const empty = {
      id: "c3",
      agents: [],
      lead: null,
    } as unknown as ChatChannel;
    const other = projects.get("p2");
    const all = offeredAgents(agents, empty, other);
    const sessions = byId<Session>({
      id: "s1",
      project_id: "p1",
      created_at: 1,
      agents: ["finch"],
    });
    expect(usualAgents(all, sessions, empty, other)).toEqual(["finch"]);
    expect(usualAgents(all, byId(), empty, other)).toEqual(["margo"]);
    expect(usualAgents([], byId(), empty, other)).toEqual([]);
  });

  test("have somebody who answers when nobody is mentioned", () => {
    expect(leadOf(["finch", "wren"], channel)).toBe("wren");
    expect(leadOf(["finch", "margo"], channel)).toBe("finch");
    expect(leadOf([], channel)).toBeUndefined();
  });
});
