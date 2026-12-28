// What can be begun in a project or from a repository, for somebody who types its
// name: a coding tool, a terminal, or another project. Each does what the menu of
// the project does, and says before it what that is.

import type { Project, WorkspaceState } from "@goober/protocol";
import { marked, written } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { readAll } from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { startIn } from "../session/start-in.ts";
import { toast } from "../settings/parts/messages.ts";
import { isRunnable, type Runnable, TOOL_NAMES } from "../tools/names.ts";
import { type RepositoryEntry, readRepositories } from "../workspaces/data.ts";
import { Searchable } from "./data/words.ts";
import type { Own } from "./entries.ts";

/** Nothing can start before somebody has seen to it on the project's own page. */
const NO_FOLDER: ReadonlySet<WorkspaceState> = new Set([
  "missing",
  "removing",
  "trashed",
  "forgotten",
]);

type What = Runnable | "terminal" | "project";
const idOf = (what: What, where: string) => `${what}-in-${where}`;

/** Where it would be, which tells two projects with the same name apart. */
function placeIn({ workspace: { branch } }: Project): string {
  const name = written(branch);
  return name === "" ? "In its folder." : `On the branch ${marked(name)}.`;
}

function toolIn(project: Project, tool: Runnable): Own {
  const name = TOOL_NAMES[tool];
  return {
    id: idOf(tool, project.id),
    kind: "action",
    of: new Searchable(written(project.name)),
    label: new Searchable(`Start ${name} in ${written(project.name)}`),
    synonyms: [],
    about: new Searchable(placeIn(project)),
    does: `Start ${name}`,
    says: `${placeIn(project)} It waits for what you type.`,
    changes: true,
    run: () => start(project.id, tool),
  };
}

const terminalIn = (project: Project): Own => ({
  id: idOf("terminal", project.id),
  kind: "action",
  of: new Searchable(written(project.name)),
  label: new Searchable(`New terminal in ${written(project.name)}`),
  synonyms: [],
  about: new Searchable(placeIn(project)),
  does: "Open a terminal",
  says: placeIn(project),
  changes: true,
  run: () => start(project.id, "terminal"),
});

function start(project: string, work: Runnable | "terminal"): void {
  startIn(project, work).catch((error) => toast({ text: explain(error) }));
}

const projectFrom = ({ id, name }: RepositoryEntry): Own => ({
  id: idOf("project", id),
  kind: "action",
  of: new Searchable(written(name)),
  label: new Searchable(`New project in ${written(name)}`),
  synonyms: [],
  about: new Searchable("A piece of work with its own branch."),
  does: "Open",
  says: "You choose its name and its branch first.",
  run: () => goTo(placeOf.newProjectIn(id)),
});

/** The one that a row stands for, as things are now. */
export function workOf(id: string): Own | undefined {
  const [, what = "", where = ""] = /^(\w+)-in-(.+)$/.exec(id) ?? [];
  if (what === "project") {
    const repository = readRepositories().get(where);
    return repository && projectFrom(repository);
  }
  const project = readAll("projects").get(where);
  if (project === undefined) return undefined;
  if (what === "terminal") return terminalIn(project);
  return isRunnable(what) ? toolIn(project, what) : undefined;
}

/**
 * All of them. The project that the user is in comes first, and then those that
 * were used last: of many that match as well, only a few are in the list.
 */
export function workEntries({
  projects,
  repositories,
  tools,
  here,
  used,
}: {
  projects: Iterable<Project>;
  repositories: Iterable<RepositoryEntry>;
  /** Those that this Mac has. */
  tools: readonly Runnable[];
  here: string | undefined;
  /** The projects in the order that they were used in. */
  used: readonly string[];
}): Own[] {
  const order = [...(here === undefined ? [] : [here]), ...used];
  const placeOfIt = ({ id }: Project) => {
    const at = order.indexOf(id);
    return at < 0 ? order.length : at;
  };
  const open = [...projects]
    .filter(
      ({ state, workspace }) =>
        state === "open" && !NO_FOLDER.has(workspace.state),
    )
    .sort((a, b) => placeOfIt(a) - placeOfIt(b));
  return [
    ...open.flatMap((project) => [
      ...tools.map((tool) => toolIn(project, tool)),
      terminalIn(project),
    ]),
    ...[...repositories].filter(({ removed }) => !removed).map(projectFrom),
  ];
}
