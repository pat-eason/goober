import type { ChatChannel, Project, Session } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  type Stop,
  shownOf,
  stopFrom,
  stopsOf,
  tree,
  withAgent,
} from "./arrange.ts";

const byId = <T extends { id: string }>(...things: Partial<T>[]) =>
  new Map(things.map((thing) => [thing.id as string, thing as T]));

test("the tree has what is there to go to, in its order", () => {
  const channels = byId<ChatChannel>(
    { id: "c1", archived: false },
    { id: "c2", archived: true },
    { id: "c3", archived: false },
  );
  const projects = byId<Project>(
    { id: "p1", channel_id: "c1", state: "open" },
    { id: "p2", channel_id: "c2", state: "open" },
    { id: "p3", channel_id: "c1", state: "closed" },
    { id: "p4", channel_id: "c1", state: "open" },
  );
  const sessions = byId<Session>(
    { id: "s1", project_id: "p1", state: "open", created_at: 2 },
    { id: "s2", project_id: "p1", state: "closed", created_at: 3 },
    { id: "s3", project_id: "p1", state: "archived", created_at: 4 },
    { id: "s4", project_id: "p3", state: "open", created_at: 5 },
    // An event brought it, so it comes last.
    { id: "s5", project_id: "p1", state: "open", created_at: 9 },
  );
  const found = tree(channels, projects, sessions).map(
    ({ channel, projects }) => [
      channel.id,
      projects.map(({ project, sessions }) => [
        project.id,
        sessions.map(({ id }) => id),
      ]),
    ],
  );
  expect(found).toEqual([
    [
      "c1",
      [
        ["p1", ["s5", "s1"]],
        ["p4", []],
      ],
    ],
    ["c3", []],
  ]);
});

const branch = (id: string, ...sessions: string[]) => ({
  project: { id } as Project,
  sessions: sessions.map((id) => ({ id }) as Session),
});

test("of what is folded the row stays where the user is, and only that", () => {
  const all = [
    {
      channel: { id: "c1" } as ChatChannel,
      projects: [branch("p1", "s1", "s2"), branch("p2", "s3")],
    },
    { channel: { id: "c2" } as ChatChannel, projects: [branch("p3", "s4")] },
  ];
  /** What is listed, and how many are not. */
  const listed = (folded: string[], here: Partial<Stop>) =>
    shownOf(all, new Set(folded), here).flatMap(
      ({ channel, projects, hidden }) => [
        `${channel.id} ${hidden.length}`,
        ...projects.flatMap(({ project, sessions, hidden }) => [
          `${project.id} ${hidden.length}`,
          ...sessions.map(({ id }) => id),
        ]),
      ],
    );
  const [here, there] = [{ project: "p1", session: "s2" }, {}];
  expect(listed([], there)).toEqual([
    "c1 0",
    "p1 0",
    "s1",
    "s2",
    "p2 0",
    "s3",
    "c2 0",
    "p3 0",
    "s4",
  ]);
  expect(listed(["p1", "c2"], there)).toEqual([
    "c1 0",
    "p1 2",
    "p2 0",
    "s3",
    "c2 1",
  ]);
  expect(listed(["p1", "c1", "c2"], here)).toEqual([
    "c1 1",
    "p1 1",
    "s2",
    "c2 1",
  ]);
  // One that is folded is one step for the keys, and it is where the user is.
  const steps = (folded: string[], here: Partial<Stop>) =>
    stopsOf(shownOf(all, new Set(folded), here)).map(
      ({ project, session }) => session ?? project,
    );
  expect(steps(["p1"], there)).toEqual(["p1", "s3", "s4"]);
  expect(steps(["p1"], here)).toEqual(["s2", "s3", "s4"]);
  expect(steps(["c1"], there)).toEqual(["s4"]);
});

test("the way around leads through all sessions, and to work without one", () => {
  const channel = {} as ChatChannel;
  const stops = stopsOf([
    { channel, projects: [branch("p1", "s1", "s2"), branch("p2")] },
    { channel, projects: [] },
    { channel, projects: [branch("p3", "s3")] },
  ]);
  const name = (stop: Stop | undefined) => stop?.session ?? stop?.project;
  expect(stops.map(name)).toEqual(["s1", "s2", "p2", "s3"]);
  const from = (here: Partial<Stop>) =>
    [1, -1].map((by) => name(stopFrom(stops, here, by as 1 | -1)));
  expect(from({ project: "p1", session: "s1" })).toEqual(["s2", "s3"]);
  expect(from({ project: "p1", session: "s2" })).toEqual(["p2", "s1"]);
  expect(from({ project: "p2" })).toEqual(["s3", "s2"]);
  expect(from({ project: "p3", session: "s3" })).toEqual(["s1", "p2"]);
  // On the page of a project, or in a session of it that is closed.
  expect(from({ project: "p1" })).toEqual(["s1", "s3"]);
  expect(from({ project: "p3", session: "closed" })).toEqual(["s3", "p2"]);
  // Somewhere else.
  expect(from({})).toEqual(["s1", "s3"]);
  expect(from({ project: "gone" })).toEqual(["s1", "s3"]);
  expect(stopFrom([], {}, 1)).toBeUndefined();
});

test("a channel has somebody who answers for as long as it has anybody", () => {
  expect(withAgent([], null, "a", true)).toEqual([["a"], "a"]);
  expect(withAgent(["a"], "a", "b", true)).toEqual([["a", "b"], "a"]);
  expect(withAgent(["a", "b"], "a", "a", false)).toEqual([["b"], "b"]);
  expect(withAgent(["a", "b"], "b", "a", false)).toEqual([["b"], "b"]);
  expect(withAgent(["b"], "b", "b", false)).toEqual([[], null]);
  // Nobody is in it twice.
  expect(withAgent(["a", "b"], "a", "a", true)).toEqual([["b", "a"], "a"]);
});
