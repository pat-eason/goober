import type { ChatChannel, Project, Session } from "@goober/protocol";
import { expect, test } from "vitest";
import { tree, withAgent } from "./arrange.ts";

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

test("a channel has somebody who answers for as long as it has anybody", () => {
  expect(withAgent([], null, "a", true)).toEqual([["a"], "a"]);
  expect(withAgent(["a"], "a", "b", true)).toEqual([["a", "b"], "a"]);
  expect(withAgent(["a", "b"], "a", "a", false)).toEqual([["b"], "b"]);
  expect(withAgent(["a", "b"], "b", "a", false)).toEqual([["b"], "b"]);
  expect(withAgent(["b"], "b", "b", false)).toEqual([[], null]);
  // Nobody is in it twice.
  expect(withAgent(["a", "b"], "a", "a", true)).toEqual([["b", "a"], "a"]);
});
