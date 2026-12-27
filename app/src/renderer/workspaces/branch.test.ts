import { expect, test } from "vitest";
import {
  branchMeant,
  inTheWay,
  isUnfinished,
  localName,
  openable,
  prefixOf,
  whyNotBranch,
} from "./branch.ts";

// The engine has the same two lists, in tests/projws_branch.rs. What is new here
// belongs there as well.
test.each([
  "feature/abc-123",
  "fix",
  "pat/ABC-9_über.größe",
  "a/b/c/d",
  "50%-faster+more",
  "release/2.0",
  "a".repeat(200),
])("a branch can be called %j", (name) => {
  expect(whyNotBranch(name)).toBeUndefined();
});

test.each([
  ["a b", /spaces/],
  ["a..b", /two dots/],
  ["a~1", /can't have ~/],
  ["a^", /can't have \^/],
  ["a:b", /can't have :/],
  ["a?", /can't have \?/],
  ["a*", /can't have \*/],
  ["a[b", /can't have \[/],
  ["a\\b", /can't have \\/],
  ["a@{b", /can't have @\{/],
  ["@", /for itself/],
  ["HEAD", /for itself/],
  ["/a", /start with a slash/],
  ["a/", /end with a slash/],
  ["a//b", /two slashes/],
  ["a.", /end with a dot/],
  [".a", /start with a dot/],
  ["a/.b", /start with a dot/],
  ["a.lock", /\.lock/],
  ["a.lock/b", /\.lock/],
  ["a\tb", /nobody can see/],
  ["a\nb", /nobody can see/],
  ["a\u{202e}b", /nobody can see/],
  ["a\u{200b}b", /nobody can see/],
  ["-a", /start with a dash/],
  ["--force", /start with a dash/],
  ["-", /start with a dash/],
  ["refs/heads/a", /Leave out/],
  ["", /Give the branch a name/],
  ["ü".repeat(150), /too long/],
])("and not %j", (name, why) => {
  expect(whyNotBranch(name)).toMatch(why);
});

test("nothing is said about a name while something has to follow", () => {
  expect(["", "feature/", "v2."].every(isUnfinished)).toBe(true);
  expect(["feature/a", "a b", "-"].some(isUnfinished)).toBe(false);
});

const names = [
  "refs/heads/main",
  "refs/heads/feature/pay",
  "refs/heads/Fix",
  "refs/remotes/origin/main",
  "refs/remotes/origin/feature/cart",
  "refs/remotes/team/eu/late",
  "refs/tags/v1",
];
const remotes = ["team", "origin", "team/eu"];

test("a name that is there, or in the way", () => {
  expect(inTheWay("main", names)).toMatchObject({ exists: true });
  expect(inTheWay("fix", names)?.says).toMatch(/only capitals/);
  expect(inTheWay("main/x", names)?.says).toMatch(/starts with main\//);
  expect(inTheWay("feature", names)?.says).toMatch(/start with feature\//);
  expect(inTheWay("Feature", names)?.says).toMatch(/start with feature\//);
  // What is only at a remote, or a tag, is no trouble.
  for (const free of ["feature/cart", "v1", "feature/pays", "mai"])
    expect(inTheWay(free, names)).toBeUndefined();
});

test("what a team puts before its branches", () => {
  expect(prefixOf("feature/abc-1")).toBe("feature/");
  expect(prefixOf("pat/web/abc-1")).toBe("pat/web/");
  expect(prefixOf("abc-1")).toBe("");
});

test("what a branch of a remote is called here", () => {
  const local = (name: string) => localName(name, remotes);
  expect(local("refs/heads/feature/pay")).toBe("feature/pay");
  expect(local("refs/remotes/origin/feature/cart")).toBe("feature/cart");
  expect(local("refs/remotes/team/eu/late")).toBe("late");
  expect(localName("refs/remotes/gone/a/b", [])).toBe("a/b");
});

test("when two remotes have a branch, the first of the remotes is meant", () => {
  const both = ["refs/remotes/fork/pay", "refs/remotes/origin/pay"];
  const meant = (typed: string, ...remotes: string[]) =>
    branchMeant(typed, both, remotes);
  expect(meant("pay", "origin", "fork")).toBe("refs/remotes/origin/pay");
  expect(meant("pay", "fork", "origin")).toBe("refs/remotes/fork/pay");
  expect(meant("fork/pay", "origin", "fork")).toBe("refs/remotes/fork/pay");
  expect(meant("pay")).toBe("refs/remotes/fork/pay");
});

test("what can be opened: each branch once, and nothing that hides something", () => {
  const all = [...names, "refs/heads/a\u{202e}b"];
  expect(openable(all, remotes)).toEqual([
    "refs/heads/main",
    "refs/heads/feature/pay",
    "refs/heads/Fix",
    "refs/remotes/origin/feature/cart",
    "refs/remotes/team/eu/late",
  ]);
});

test.each([
  ["main", "refs/heads/main"],
  [" feature/pay ", "refs/heads/feature/pay"],
  ["refs/heads/Fix", "refs/heads/Fix"],
  // As a pull request has it, and as git does.
  ["feature/cart", "refs/remotes/origin/feature/cart"],
  ["origin/feature/cart", "refs/remotes/origin/feature/cart"],
  // The one that follows it is here.
  ["origin/main", "refs/heads/main"],
  ["v1", undefined],
  ["gone", undefined],
  ["", undefined],
])("%j means %j", (typed, ref) => {
  expect(branchMeant(typed, names, remotes)).toBe(ref);
});
