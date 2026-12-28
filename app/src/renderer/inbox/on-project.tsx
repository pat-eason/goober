// On the row of a project: what waits there and has no mark on a row below it,
// such as a setup that failed or a build that is over. Nothing is marked twice,
// so what waits in a tab of a session is on the row of that session alone.
//
// It is the dot of the list on Home and not the ring of a tab, because it leads
// to the list. It is amber only when somebody waits for one of them.

import type { InboxItem, Project, Session, StoredText } from "@goober/protocol";
import { useEffect, useMemo, useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { useThingsWaitingIn } from "../workarea/data/marks.ts";
import { useInbox } from "./data/inbox.ts";
import { withoutRow } from "./data/without-row.ts";
import "./inbox.css";
import { StateOfAll } from "./state.tsx";
import { showWaiting } from "./view.ts";
import { inProject } from "./words.ts";

/**
 * The marks of the tabs and the list are asked for one after the other. What is
 * in only one of them for a moment has just come, or was just answered.
 */
const SETTLES_MS = 400;

/** Those of `ids` that have been there for a moment. */
function useSettled(ids: string): ReadonlySet<string> {
  const [settled, setSettled] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setSettled(ids), SETTLES_MS);
    return () => clearTimeout(timer);
  }, [ids]);
  return useMemo(() => new Set(settled.split(" ")), [settled]);
}

/**
 * `sessions` are those with a row, each of its own or together with others. What
 * waits in one that is folded is out of sight, and is said here.
 */
export function WaitingInProject({
  project: { id, name },
  sessions,
}: {
  project: Project;
  sessions: readonly Session[];
}) {
  const inbox = useInbox();
  const marked = useThingsWaitingIn(sessions, id);
  const rows = new Set(sessions.map(({ id }) => id));
  const all = withoutRow(inbox?.items ?? [], id, rows, marked);
  const settled = useSettled(all.map(({ id }) => id).join(" "));
  return (
    <Waiting name={name} items={all.filter(({ id }) => settled.has(id))} />
  );
}

/** On the row of a channel, for its projects that have none while it is folded. */
export function WaitingInChannel({
  name,
  hidden,
}: {
  name: StoredText;
  hidden: readonly Pick<Project, "id">[];
}) {
  const inbox = useInbox();
  const projects = new Set<string | null>(hidden.map(({ id }) => id));
  const items = (inbox?.items ?? []).filter((it) =>
    projects.has(it.project_id),
  );
  return <Waiting name={name} items={items} />;
}

function Waiting({
  name,
  items,
}: {
  name: StoredText;
  items: readonly InboxItem[];
}) {
  const [first] = items;
  if (first === undefined) return null;
  const says = inProject(items);
  return (
    <button
      type="button"
      className="tree-waiting"
      title={says}
      data-many={items.length > 1 || undefined}
      onClick={() => showWaiting(first.id)}
    >
      {items.length > 1 && (
        <span aria-hidden="true">{items.length.toLocaleString("en")}</span>
      )}
      <StateOfAll of={items} />
      <span className="unseen">
        {plainName(name)}: {says}. Show it
      </span>
    </button>
  );
}
