// What the parts draw from what they are given. That they ask for the right
// thing, and what a click does, is in e2e/tools.spec.ts.

import type { CodingRunLive, CodingToolHooks } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { HowToTrust, reportingPage } = await import("./guide.tsx");
const { NoPark, RunNote } = await import("./run.tsx");
const { RUNNABLE, TOOL_NAMES } = await import("./names.ts");

const { claude: CLAUDE, codex: CODEX } = TOOL_NAMES;

/** What somebody reads. */
const textOf = (html: string): string =>
  html
    .replace(/<(p|li|h\d|ul|ol|div|section|summary)\b[^>]*>/g, "\n")
    .replace(/<[^>]+>/g, "")
    .replaceAll("&#x27;", "'")
    .replaceAll("&quot;", '"')
    .replaceAll("&amp;", "&");

const EVENTS = ["Begin", "Ask", "End"];
const hooks = (path: string): CodingToolHooks => {
  const begins = `'${path}/goober-hook' --tool codex`;
  return {
    begins,
    to_trust: EVENTS.map((event) => ({ event, command: `${begins} ${event}` })),
    by_hand: "[[hooks.Begin]]\n",
    last_run_reported: null,
  };
};
const guide = (value: CodingToolHooks) =>
  renderToStaticMarkup(<HowToTrust name={CODEX} hooks={value} />);
const commandsIn = (html: string): string[] =>
  [...html.matchAll(/<code[^>]*data-event="\w+">(.*?)<\/code>/g)].map(
    ([, command = ""]) => textOf(command),
  );

describe("the page about trust", () => {
  test.each(["/Applications/Goober.app/Contents", '/Some One\'s/new "disk"'])(
    "shows each command as it is, from %s",
    (path) => {
      const value = hooks(path);
      const commands = value.to_trust.map(({ command }) => command);
      expect(commandsIn(guide(value))).toEqual(commands);
    },
  );

  test("takes no part of a command from anywhere but the engine", () => {
    // An engine that is newer than this window can pass them another way.
    const { begins } = hooks("/x");
    const commands = [`${begins} Begin --more`, `'/y/other' Begin`, "Begin"];
    const to_trust = commands.map((command) => ({ event: "Begin", command }));
    for (const each of to_trust)
      expect(commandsIn(guide({ ...hooks("/x"), to_trust: [each] }))).toEqual([
        each.command,
      ]);
  });

  test("a character that hides something is shown", () => {
    const value = hooks("/new\u202efolder");
    expect(guide(value)).not.toContain("\u202e");
    const command = `${value.begins} Begin\u202e; more`;
    const to_trust = [{ event: "Begin", command }];
    expect(guide({ ...hooks("/x"), to_trust })).not.toContain("\u202e");
  });

  test("says how many, where they come from, and what follows the end", () => {
    const text = textOf(guide(hooks("/x")));
    // A project can bring a goober-hook of its own, but not this source.
    expect(text).toContain(
      "Trust only the three whose source is Session flags.",
    );
    expect(text).toContain(
      "One that says Project config comes with the project, even if its command looks like one of these.",
    );
    expect(text).not.toContain("...goober-hook");
    // One key on Codex's first page accepts everything it has found.
    expect(text).toContain("Don't press t on this first page");
    expect(text).toContain(
      "after the name of the event there is nothing more.",
    );
    expect(text).toContain("reports nothing before your first message");
    // What to compare comes before the list to compare with.
    expect(text.indexOf("Compare the folder")).toBeLessThan(
      text.indexOf("--tool codex Begin"),
    );
  });

  test("never tells anybody to trust more than these", () => {
    const { title, lead } = reportingPage;
    const text = `${title} ${lead} ${textOf(guide(hooks("/x")))}`;
    const about = text.match(/[^.\n]*\btrust[^.\n]*/gi) ?? [];
    expect(about.length).toBeGreaterThan(3);
    for (const sentence of about)
      expect(sentence).not.toMatch(
        /folder|project|\b(all|every|always)\b|bypass|skip/i,
      );
  });

  test("says only what the last run has shown", () => {
    const say = (last_run_reported: boolean | null) =>
      textOf(guide({ ...hooks("/x"), last_run_reported }));
    expect(say(null)).not.toContain("last run");
    expect(say(true)).toContain("so there is nothing left to do");
    expect(say(false)).toContain("If you sent it a message");
  });

  test("a tool that asks for no trust has nothing to do", () => {
    const none = { begins: null, to_trust: [], by_hand: null };
    const text = textOf(
      renderToStaticMarkup(
        <HowToTrust
          name={CLAUDE}
          hooks={{ ...none, last_run_reported: null }}
        />,
      ),
    );
    expect(text.trim()).toBe(
      `${CLAUDE} reports by itself. There is nothing to do.`,
    );
  });
});

describe("for a screen with a run", () => {
  const quiet = {
    question: null,
    running: 0,
    wakeups: 0,
    reported_at: null,
    last_step: null,
  };
  const note = (tool: string, reason: CodingRunLive["reason"]) =>
    renderToStaticMarkup(
      <RunNote run={{ tool, live: { ...quiet, reason } }} />,
    );

  test("each run names its own tool", () => {
    for (const reason of ["not_reported", "untracked", "silent"] as const) {
      expect(textOf(note("claude", reason))).toContain(CLAUDE);
      expect(textOf(note("claude", reason))).not.toContain(CODEX);
      expect(textOf(note("codex", reason))).toContain(CODEX);
      expect(textOf(note("codex", reason))).not.toContain(CLAUDE);
    }
    expect(note("codex", null)).toBe("");
  });

  test("only one that asks for trust leads to the page about it", () => {
    expect(note("codex", "untracked")).toContain(
      'href="#/settings/tools/reporting"',
    );
    expect(note("codex", "not_reported")).not.toContain("href");
    expect(note("claude", "untracked")).not.toContain("href");
  });

  test("codex_no_park_offered", () => {
    const shown = RUNNABLE.map((tool) =>
      textOf(renderToStaticMarkup(<NoPark tool={tool} />)).trim(),
    );
    expect(shown).toEqual([
      "",
      `${CODEX} can't be parked, because it doesn't tell Goober what is still running. Close the terminal, then resume it here.`,
    ]);
  });
});
