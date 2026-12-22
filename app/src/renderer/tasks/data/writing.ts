// The drafts of this window, and which tasks are opened in it.

import type { Task } from "@goober/protocol";
import { useSyncExternalStore } from "react";
import { written } from "../../identifiers/names.tsx";
import { listen } from "../../nav/data/workspace.ts";
import { type Draft, type Drafted, Drafts, type Words } from "./drafts.ts";
import type { Plan } from "./lists.ts";

export const drafts = new Drafts(localStorage);

window.addEventListener("storage", ({ key }) => drafts.changed(key));

listen((message) => {
  if (message.push !== "event") return;
  const { kind, entity_id: gone } = message;
  if (kind === "task.purged") drafts.forgetWhere((id) => id === gone);
  // The tasks of its plan are still there, and what was to be a new one isn't.
  if (kind === "session.purged")
    drafts.forgetWhere((_id, { plan, from }) => plan === gone && !from);
  if (kind === "project.purged")
    drafts.forgetWhere((_id, _draft, project) => project === gone);
});

export const useDrafts = (project: string): Drafted =>
  useSyncExternalStore(drafts.watch, () => drafts.of(project));

/** What a task says, as it is in the fields when somebody begins to change it. */
export const wordsOf = ({
  title,
  details,
  done_when,
}: Pick<Task, "title" | "details" | "done_when">): Words => ({
  title: written(title),
  details: written(details),
  doneWhen: written(done_when),
});

/** Begin to change a task, with other words than its own if there are some. */
export function edit(task: Task, plan: Plan, words?: Words): void {
  const { id, project_id, number, revision } = task;
  const known = drafts.of(project_id).get(id);
  if (known !== undefined && words === undefined) return;
  const now = wordsOf(task);
  const draft: Draft = {
    words: words ?? now,
    plan,
    from: { number, revision, words: now },
  };
  drafts.write(project_id, id, draft);
}

// What is opened ---------------------------------------------------------------

/** Of this window, and for as long as it is there. */
let opened: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

const watchOpened = (changed: () => void): (() => void) => {
  listeners.add(changed);
  return () => listeners.delete(changed);
};

export function setOpened(what: string, isOpen: boolean): void {
  if (opened.has(what) === isOpen) return;
  const now = new Set(opened);
  if (isOpen) now.add(what);
  else now.delete(what);
  opened = now;
  for (const listener of [...listeners]) listener();
}

/** Whether this is opened, by a name of its own. A task has its id. */
export const useOpened = (what: string): boolean =>
  useSyncExternalStore(watchOpened, () => opened.has(what));
