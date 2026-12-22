// The coding tools: which of them are here, which one builds, and how many of
// them at once are too many. What is known about each tool is in tools/.

import { SETTINGS } from "@goober/protocol";
import { useId } from "react";
import { Refusal } from "../nav/data/problems.ts";
import { setSetting, useSetting } from "../nav/data/workspace.ts";
import { ToolCard } from "../tools/card.tsx";
import { useTools } from "../tools/found.ts";
import { reportingPage } from "../tools/guide.tsx";
import {
  nameOf,
  PROGRAMS,
  RUNNABLE,
  type Runnable,
  TOOL_NAMES,
} from "../tools/names.ts";
import { answerWords } from "../tools/words.ts";
import { Problem, useSaving } from "./parts/parts.tsx";
import { SavedText, UNCHANGED } from "./parts/saved.tsx";
import type { Section } from "./section.ts";

export { TOOL_NAMES };

const { min, max } = SETTINGS["tools.warn_above"];

const pathOf = (tool: Runnable) => `tools.${tool}.path` as const;

function Tools({ rest }: { rest: readonly string[] }) {
  const tools = useTools();
  const chosen = useSetting("tools.build_with");
  const warn = useSetting("tools.warn_above");
  const { problem, run } = useSaving(UNCHANGED);
  const set = useId();
  return (
    <>
      <div className="tools">
        <p className="tool-answer" role="status">
          {answerWords(tools, chosen)}
        </p>
        <fieldset className="plain" data-setting-id="tools.build_with">
          <legend className="unseen">Coding tool for new builds</legend>
          {RUNNABLE.map((tool) => (
            <ToolCard
              key={tool}
              tool={tool}
              look={tools[tool]}
              wanted={rest[0] === pathOf(tool)}
              choice={
                // One that can't build is not offered. The one that is chosen
                // stays, also when it is gone.
                (tool === chosen || tools[tool].found?.is === "ready") && (
                  <label className="tool-choice">
                    <input
                      type="radio"
                      name={set}
                      aria-label={`Use for new builds: ${nameOf(tool)}`}
                      checked={tool === chosen}
                      onChange={() =>
                        void run(() => setSetting("tools.build_with", tool))
                      }
                    />
                    Use for new builds
                  </label>
                )
              }
            />
          ))}
          {problem !== undefined && <Problem>{problem}</Problem>}
        </fieldset>
      </div>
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
  lead: "One of these does the building, and you need only one. It uses your own sign-in, which Goober never reads.",
  synonyms: ["hooks", "reporting", "trust"],
  controls: [
    {
      id: "tools.build_with",
      label: "Coding tool for new builds",
      kind: "choice",
      synonyms: ["CLI", "coding agent", ...RUNNABLE.map(nameOf)],
    },
    ...RUNNABLE.map((tool) => ({
      id: pathOf(tool),
      label: `Where ${nameOf(tool)} is`,
      kind: "text" as const,
      synonyms: [
        `path to ${PROGRAMS[tool]}`,
        `install ${nameOf(tool)}`,
        `${nameOf(tool)} not found`,
      ] as const,
    })),
    {
      id: "tools.warn_above",
      label: "Warn me above this many running at once",
      kind: "number",
      synonyms: ["memory", "sessions", "too many", "limit"],
    },
  ],
  pages: [reportingPage],
  Component: Tools,
};
