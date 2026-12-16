import { type CodingTool, SETTINGS } from "@goober/protocol";
import { Refusal } from "../nav/data/problems.ts";
import { setSetting, useSetting } from "../nav/data/workspace.ts";
import { Problem, useSaving } from "./parts/parts.tsx";
import { SavedText, UNCHANGED } from "./parts/saved.tsx";
import type { Section } from "./section.ts";

/** What each program calls itself. */
export const TOOL_NAMES: Readonly<Record<CodingTool, string>> = {
  claude: "Claude Code",
  codex: "Codex",
  opencode: "opencode",
  pi: "pi",
};

const { min, max } = SETTINGS["tools.warn_above"];

function Tools() {
  const chosen = useSetting("tools.build_with");
  const warn = useSetting("tools.warn_above");
  const { problem, run } = useSaving(UNCHANGED);
  return (
    <>
      <fieldset className="rows plain" data-setting-id="tools.build_with">
        <legend className="unseen">Coding tool for new builds</legend>
        {SETTINGS["tools.build_with"].names.map((tool) => (
          <label key={tool} className="row pick">
            <input
              type="radio"
              name="tool"
              checked={tool === chosen}
              onChange={() =>
                void run(() => setSetting("tools.build_with", tool))
              }
            />
            <span className="about-name">{TOOL_NAMES[tool]}</span>
          </label>
        ))}
        {problem !== undefined && <Problem>{problem}</Problem>}
      </fieldset>
      <p className="note">
        The marked tool is used for new builds unless a project says otherwise.
        Each tool uses its own sign-in, which Goober never reads.
      </p>
      <SavedText
        data-setting-id="tools.warn_above"
        label="Warn me above this many running at once"
        note="Each one uses 100 to 150 MB, plus whatever it runs. Goober warns, and never blocks."
        aside
        inputMode="numeric"
        value={warn === undefined ? "" : String(warn)}
        save={async (text) => {
          if (!/^\s*\d{1,4}\s*$/.test(text))
            throw new Refusal(`Enter a whole number from ${min} to ${max}.`);
          await setSetting("tools.warn_above", Number(text));
        }}
      />
    </>
  );
}

export const tools: Section = {
  id: "tools",
  label: "Coding tools",
  title: "Coding tools",
  lead: "The tools Goober starts to do the building.",
  controls: [
    {
      id: "tools.build_with",
      label: "Coding tool for new builds",
      kind: "choice",
      synonyms: ["CLI", "coding agent", ...Object.values(TOOL_NAMES)],
    },
    {
      id: "tools.warn_above",
      label: "Warn me above this many running at once",
      kind: "number",
      synonyms: ["memory", "sessions", "too many", "limit"],
    },
  ],
  Component: Tools,
};
