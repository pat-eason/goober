// A coding tool that is over: what has changed where it worked, and the way to that.
// It is what somebody looks at next, with what the tool said last beside it.

import type { InboxItem, WorkNumbers } from "@goober/protocol";
import { Lines } from "../drawer/lines.tsx";
import { written } from "../identifiers/names.tsx";
import { useOne } from "../nav/data/workspace.ts";
import { Button, Problem, useAction } from "../settings/parts/parts.tsx";
import { useOverview } from "../work/data.ts";
import { files, NONE } from "../work/words.ts";
import { useRuns } from "../workarea/data/runs.ts";
import { GoOn, useCanGoOnWith } from "./go-on.tsx";
import { type WayThere, wayTo, wayToChanges } from "./places.ts";
import { changedSince, SEE_CHANGES } from "./words.ts";

/**
 * What has changed. Undefined while nobody knows, and when it worked somewhere else
 * than in the project's own folder.
 */
export function useChanged({
  about,
  project_id,
  since,
}: Pick<InboxItem, "project_id" | "since"> & {
  about: Pick<InboxItem["about"], "run_id">;
}): WorkNumbers | undefined {
  const run = useRuns().get(about.run_id ?? "");
  const path = written(useOne("projects", project_id ?? "")?.workspace.path);
  const known = useOverview()?.items;
  const changes = known?.find((it) => it.project_id === project_id)?.changes;
  const isThere = path !== "" && written(run?.folder) === path;
  if (!isThere || changes?.state !== "read") return undefined;
  // Whoever looked before it was over doesn't know what it has done at the end.
  const isKnown = changes.files > 0 || changes.read_at >= since;
  return isKnown ? changes : undefined;
}

export function Changed({ item }: { item: InboxItem }) {
  const changed = useChanged(item);
  const project = useOne("projects", item.project_id ?? "");
  if (changed === undefined || project === undefined) return null;
  const { files: count, added, removed, is_all } = changed;
  return (
    <p className="waiting-changed">
      <span className="soft">
        {changedSince(project.workspace.kind, count > 0)}
      </span>
      {count > 0 && (
        <>
          {files(count, is_all)}
          <Lines added={added} removed={removed} />
        </>
      )}
    </p>
  );
}

/** The same in a line of the list, to see at a glance which one is quick to look at. */
export function HowMuch({ item }: { item: InboxItem }) {
  const changed = useChanged(item);
  if (changed === undefined) return null;
  const { files: count, added, removed, is_all } = changed;
  return (
    <span className="waiting-much">
      <span className="soft">{count === 0 ? NONE : files(count, is_all)}</span>
      {count > 0 && <Lines added={added} removed={removed} />}
    </span>
  );
}

export function AfterRun({ item }: { item: InboxItem }) {
  const changed = useChanged(item);
  const { busy, problem, run } = useAction();
  const there = wayTo(item);
  const changes = changed && changed.files > 0 ? wayToChanges(item) : undefined;
  const canGoOn = useCanGoOnWith(item);
  const button = (way: WayThere | undefined, isMain: boolean) =>
    way && (
      <Button
        weight={isMain ? "main" : "second"}
        busy={busy}
        onClick={() => void run(way.go)}
      >
        {way.label}
      </Button>
    );
  return (
    <>
      {/* It was cut off, so nobody has to look at what it did before it is done. */}
      {canGoOn && <GoOn item={item} />}
      {button(changes && { label: SEE_CHANGES, go: changes }, !canGoOn)}
      {button(there, changes === undefined && !canGoOn)}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </>
  );
}
