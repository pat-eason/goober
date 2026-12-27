import { expect, test, vi } from "vitest";

// Nothing here asks the engine or keeps a text. What is needed for it is there all
// the same.
vi.stubGlobal("window", {
  goober: { onStatus() {}, onDelivery() {} },
  addEventListener() {},
});
vi.stubGlobal("document", { addEventListener() {} });
vi.stubGlobal("localStorage", { length: 0, getItem: () => null });
const { chooseTool, lastTool } = await import("./tools.ts");

type Found = Parameters<typeof chooseTool>[0]["claude"]["found"];
const READY = { is: "ready" } as Found;
const MISSING = { is: "missing" } as Found;
const looks = (claude: Found, codex: Found) => ({
  claude: { found: claude },
  codex: { found: codex },
});
/** The run before, what the project has, and what the settings have. */
const FRESH = [undefined, null, "claude"];

const run = (tool: string, created_at: number, project_id = "p") => ({
  tool,
  created_at,
  project_id,
});

test("the one that built here last comes first", () => {
  const runs = [run("codex", 2), run("claude", 1), run("claude", 9, "other")];
  expect(lastTool(runs, "p")).toBe("codex");
  expect(lastTool(runs, "none")).toBeUndefined();
  // One that Goober can't start yet is nothing to offer.
  expect(lastTool([run("codex", 1), run("opencode", 2)], "p")).toBe("codex");

  const both = looks(READY, READY);
  expect(chooseTool(both, ["codex", "claude", "claude"], undefined)).toEqual({
    tool: "codex",
    offered: ["codex", "claude"],
    other: "claude",
    isNone: false,
    isMeant: true,
  });
  // Then what the project has, and then what the settings have.
  expect(chooseTool(both, [undefined, "codex", "claude"], undefined).tool).toBe(
    "codex",
  );
  expect(chooseTool(both, FRESH, undefined).tool).toBe("claude");
});

test("with one of them there is no choice, whichever it is", () => {
  expect(chooseTool(looks(MISSING, READY), FRESH, undefined)).toMatchObject({
    tool: "codex",
    offered: ["codex"],
    other: undefined,
  });
  expect(chooseTool(looks(READY, MISSING), FRESH, undefined)).toMatchObject({
    tool: "claude",
    offered: ["claude"],
    other: undefined,
  });
});

test("what the user chose stays, so that the page can say what is wrong", () => {
  expect(chooseTool(looks(READY, MISSING), FRESH, "codex")).toMatchObject({
    tool: "codex",
    other: "claude",
  });
  // The page never asks for something that Goober can't start.
  expect(chooseTool(looks(READY, READY), FRESH, "opencode").tool).toBe(
    "claude",
  );
});

test("no name is made up for a button while nothing is known", () => {
  const nothing = looks(undefined, undefined);
  expect(chooseTool(nothing, FRESH, undefined)).toMatchObject({
    isNone: false,
    isMeant: false,
  });
  // Somebody has set it, or it has built here.
  for (const usual of [
    [undefined, null, "codex"],
    [undefined, "claude", "claude"],
    ["claude", null, "claude"],
  ])
    expect(chooseTool(nothing, usual, undefined).isMeant).toBe(true);
  expect(chooseTool(looks(READY, undefined), FRESH, undefined).isMeant).toBe(
    true,
  );
});

test("there is none only when Goober has looked for all of them", () => {
  expect(chooseTool(looks(MISSING, undefined), FRESH, undefined).isNone).toBe(
    false,
  );
  expect(chooseTool(looks(MISSING, MISSING), FRESH, undefined)).toMatchObject({
    isNone: true,
    offered: [],
    other: undefined,
  });
});

test("one that can't be started is no reason to say that there is none", () => {
  for (const is of ["silent", "shell", "too_old", "unsupported", "failed"])
    expect(
      chooseTool(looks({ is } as Found, MISSING), FRESH, undefined),
    ).toMatchObject({ isNone: false, tool: "claude", offered: [] });
});
