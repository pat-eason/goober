// What a line says in one glance: what it is, what it is about, and whose it is.

import type { InboxItem } from "@goober/protocol";
import { ProjectMark } from "../identifiers/marks.tsx";
import { Name, written } from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { useTitleOfRun } from "../workarea/kinds/coding-run.tsx";
import { Said, Words } from "./quote.tsx";

/** `title` is Goober's, and `about` can be from anybody. */
export const What = ({
  title,
  about,
  isQuestion = false,
  isSaid = isQuestion,
}: {
  title: string;
  about: string;
  /** Then `about` says all of it, and the title is only for a screen reader. */
  isQuestion?: boolean;
  /** An agent wrote `about`, and it is no name and nothing that would run. */
  isSaid?: boolean;
}) => (
  <span className="waiting-what">
    <span className={isQuestion ? "unseen" : "waiting-title"}>
      {about === "" ? title : `${title}:`}
    </span>
    {about !== "" && (
      <span className="soft">
        {" "}
        {isSaid ? <Said of={about} /> : <Words of={about} />}
      </span>
    )}
  </span>
);

/** Whether what `gistOf` says is from an agent, and nothing that a tool would run. */
export const isSaid = ({ detail }: InboxItem): boolean =>
  "decision" in detail || "tasks" in detail;

/**
 * What tells an item from others of its kind. `work` is what a coding tool says
 * that it works on: several can be in one session.
 */
export function gistOf(
  { detail, about, count, names }: InboxItem,
  work?: string,
): string {
  if ("decision" in detail) return written(detail.decision.question);
  if ("tasks" in detail) {
    const first = detail.tasks.first[0]?.title ?? "";
    const more = (count ?? 1) - 1;
    return more > 0 ? `${first} and ${more} more` : first;
  }
  if ("spending" in detail) return names.agent ?? "";
  // What it asks, or else what it is about or where it runs. The title has its name.
  const asked = "question" in detail ? detail.question.question.text : null;
  return about.tool === null ? "" : (asked ?? work ?? names.session ?? "");
}

export const useGist = (item: InboxItem): string =>
  gistOf(item, useTitleOfRun(item.about.run_id));

/** Nothing for what is about all of Goober. */
export function ProjectOf({ id }: { id: string | null }) {
  const project = useOne("projects", id ?? "");
  return project === undefined ? null : (
    <span className="waiting-project soft">
      <ProjectMark color={project.color} icon={project.icon} />
      <Name of={project.name} />
    </span>
  );
}
