// Starting a terminal or a coding tool in a project. Everything that has a button,
// a key or an entry for that comes here, and only for what the user has pressed.
//
// The folder of a new project can still be on its way. Then what was asked for
// waits for it, and starts as soon as it is there. It is kept in this window: who
// closes the window before that has not started anything.

import type { Place, Project, WorkspaceState } from "@goober/protocol";
import { create } from "zustand";
import { plainName } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import { known, readAll, watchThings } from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { nameOf, type Runnable } from "../tools/names.ts";
import type { Area } from "../workarea/data/area.ts";
import { areaOf, areaOnDisplay } from "../workarea/data/areas.ts";
import { isTextField } from "../workarea/keyboard.ts";
import { startRun, tellWhyNot } from "../workarea/kinds/start-run.ts";
import { startTerminal } from "../workarea/kinds/terminal.tsx";
import type { OpenWhere } from "../workarea/open-tab.ts";

/** What can be started: a shell, or one of the coding tools. */
export type Work = "terminal" | Runnable;

interface Wish {
  readonly place: Place;
  readonly work: Work;
  readonly where: OpenWhere;
}

/** By the id of the project, in the order that they were asked for. */
type Wishes = Readonly<Record<string, readonly Wish[]>>;
const useWishes = create<Wishes>()(() => ({}));

const NONE: readonly Wish[] = [];

/** The folder is being made, and nothing can run in it before that is done. */
export const isComing = (state: WorkspaceState): boolean =>
  state === "creating" || state === "setup_running";

const list = new Intl.ListFormat("en");

const calls = (work: Work, count: number): string => {
  if (work !== "terminal") return nameOf(work);
  return count === 1 ? "a terminal" : `${count} terminals`;
};

/** Such as "Codex and 2 terminals", for a sentence. */
function named(wishes: readonly Wish[]): string {
  const each = Map.groupBy(wishes, ({ work }) => work);
  return list.format([...each].map(([work, all]) => calls(work, all.length)));
}

const upper = (text: string): string =>
  text.charAt(0).toUpperCase() + text.slice(1);

/** What waits for the folder of this project, for the start of a sentence. */
export function useWaitingWork(
  project: string,
): { name: string; many: boolean } | undefined {
  const wishes = useWishes((all) => all[project]) ?? NONE;
  if (wishes.length === 0) return undefined;
  return { name: upper(named(wishes)), many: wishes.length > 1 };
}

/** The user doesn't want them any more. */
export const forgetWork = (project: string): void =>
  useWishes.setState({ [project]: NONE });

/** Once the session is there, they belong to it like everything else. */
export function moveWork(project: string, session: string): void {
  const wishes = useWishes.getState()[project] ?? NONE;
  if (wishes.length > 0)
    useWishes.setState({
      [project]: wishes.map((wish) => ({ ...wish, place: { session } })),
    });
}

/**
 * Start it in this area, or have it wait for the folder. It says by itself when
 * it can't be started. Resolves when there is nothing more to wait for here.
 */
export async function startWork(
  area: Area,
  project: string | undefined,
  work: Work,
  where: OpenWhere = "pane_in_use",
): Promise<void> {
  const folder = readAll("projects").get(project ?? "")?.workspace.state;
  if (project === undefined || folder === undefined || !isComing(folder))
    return carryOut(area, project, work, where);
  const wishes = useWishes.getState()[project] ?? NONE;
  // A second click on the same tool is impatience, and means one.
  const isNew = work === "terminal" || !wishes.some((it) => it.work === work);
  const all = isNew ? [...wishes, { place: area.place, work, where }] : wishes;
  useWishes.setState({ [project]: all });
  announce(`${upper(calls(work, 1))} starts once the folder is ready.`);
}

async function carryOut(
  area: Area,
  project: string | undefined,
  work: Work,
  where: OpenWhere,
): Promise<void> {
  if (work === "terminal")
    return startTerminal(area, project, where).catch((error) => {
      toast({ text: explain(error) });
    });
  if (project === undefined) {
    toast({ text: "A coding tool works in a project. Open one first." });
    return;
  }
  return startRun(area, project, work, where).catch((error) =>
    tellWhyNot(work, error),
  );
}

// Once it is there ----------------------------------------------------------------

/** Somebody is in the middle of a text. It stays in front of them. */
function isWriting(): boolean {
  const { activeElement: at } = document;
  return isTextField(at) && (at as HTMLInputElement).value !== "";
}

async function carryOutAll(wishes: readonly Wish[]): Promise<void> {
  // One after the other, so that they come in the order they were asked for in.
  for (const { place, work, where } of wishes) {
    const area = areaOf(place);
    const isBehind = isWriting() && areaOnDisplay() === area;
    await carryOut(
      area,
      projectOf(place),
      work,
      isBehind && where === "pane_in_use" ? "behind" : where,
    );
  }
}

function projectOf(place: Place): string | undefined {
  if (place === "home") return undefined;
  if ("new" in place) return place.new;
  return readAll("sessions").get(place.session)?.project_id;
}

function look(id: string, project: Project | undefined): void {
  const wishes = useWishes.getState()[id] ?? NONE;
  if (wishes.length === 0) return;
  const { state } = project?.workspace ?? {};
  // Who takes the folder as it is after a setup that failed still wants them, and
  // so does who has it made again. They start in this project or nowhere.
  const waits =
    project?.state === "open" &&
    state !== undefined &&
    (isComing(state) || state === "setup_failed" || state === "missing");
  if (waits) return;
  forgetWork(id);
  if (project?.state === "open" && state === "ready") void carryOutAll(wishes);
  // When it has gone for good, whoever has asked for it hears that.
  else if (project !== undefined)
    toast({
      text: `${upper(named(wishes))} didn't start, because the folder of ${plainName(project.name)} isn't there.`,
    });
}

watchThings(() => {
  // What isn't known at the moment is not gone.
  if (known().phase !== "ready") return;
  const projects = readAll("projects");
  for (const id of Object.keys(useWishes.getState()))
    look(id, projects.get(id));
});
