// The coding tool of one project: which one builds there, whether it can, and
// whether the project brings settings of its own for it.

import type { CodingTool, Project } from "@goober/protocol";
import { type ReactNode, useCallback } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { updateProject, useSetting } from "../nav/data/workspace.ts";
import { placeOf } from "../nav/places.ts";
import { SavedChoice } from "../settings/parts/saved.tsx";
import { call } from "../shell/engine.ts";
import { unhidden } from "../shell/hidden.ts";
import { useTools } from "./found.ts";
import { isRunnable, nameOf, RUNNABLE } from "./names.ts";
import { absentWords, projectWords } from "./words.ts";
import "./tools.css";

type Choice = CodingTool | "";

/**
 * Offers what can build now. What the project or the settings have stays in the
 * list when it can't, with the reason, because the list has to say what is.
 */
export function ProjectTool({
  project: { id, coding_tool: own },
  disabled,
}: {
  project: Project;
  disabled: boolean;
}) {
  const usual = useSetting("tools.build_with") ?? "claude";
  const looks = useTools();
  const lookOf = (tool: string) => (isRunnable(tool) ? looks[tool] : undefined);
  const label = (tool: CodingTool, before = "") => {
    const absent = absentWords(lookOf(tool));
    return `${nameOf(tool)}${before}${absent === undefined ? "" : ` (${absent})`}`;
  };
  const offered = RUNNABLE.filter(
    (tool) => tool === own || looks[tool].found?.is === "ready",
  );
  const options: [Choice, string][] = [
    ["", label(usual, ", from Settings")],
    ...offered.map((tool): [Choice, string] => [tool, label(tool)]),
  ];
  if (own !== null && !isRunnable(own)) options.push([own, label(own)]);
  const builds = own ?? usual;
  return (
    <>
      <SavedChoice<Choice>
        label="Coding tool for new builds"
        disabled={disabled}
        value={own ?? ""}
        options={options}
        note={
          <>
            {projectWords(
              builds,
              lookOf(builds),
              offered.some((tool) => tool !== builds),
            )}{" "}
            <a href={placeOf.tools}>Your coding tools</a>
          </>
        }
        save={(coding_tool) => updateProject({ id, coding_tool })}
      />
      <OwnSettings tool={builds} project={id} />
    </>
  );
}

/**
 * A plain notice for wherever a run is about to start: the project brings
 * settings for this tool. Goober has not opened them and thinks nothing of them.
 * There is none when it brings none.
 */
export function OwnSettings({
  tool,
  project,
  folder,
  open,
}: {
  tool: string;
  project: string;
  /** Where the run would work. The project's workspace if it is left out. */
  folder?: string;
  /** Shows one of the folders, on a screen that can. */
  open?: (folder: string) => void;
}): ReactNode {
  const ask = useCallback(
    () =>
      call("coding_tool.project_settings", {
        tool,
        project_id: project,
        ...(folder !== undefined && { folder }),
      }),
    [tool, project, folder],
  );
  const { answer } = useAnswer(ask);
  // When Goober can't look, it can't start anything there either, and whatever
  // starts it says so.
  if (answer.state !== "answered" || answer.value.folders.length === 0)
    return null;
  const { folders } = answer.value;
  return (
    <div className="tool-own" role="note">
      <p>This project has its own {nameOf(tool)} settings.</p>
      <ul>
        {folders.map((each) => (
          <li key={each} className="code">
            {open === undefined ? (
              unhidden(each, "")
            ) : (
              <button type="button" onClick={() => open(each)}>
                {unhidden(each, "")}
              </button>
            )}
          </li>
        ))}
      </ul>
      <p className="note">
        They come with its files. Goober hasn't opened them.
      </p>
    </div>
  );
}
