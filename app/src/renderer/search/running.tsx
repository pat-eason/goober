// The terminals and the coding tools that run, for somebody who types what one of
// them works on, or the name of its tool. The tools are there before that too.
// Return goes to its tab, wherever that is.

import { useMemo, useState } from "react";
import { marked, written } from "../identifiers/names.tsx";
import { AskedBy } from "../inbox/asked.tsx";
import { explain } from "../nav/data/problems.ts";
import { readAll } from "../nav/data/workspace.ts";
import { type Program, programOf } from "../running/data.ts";
import { runWords } from "../running/words.ts";
import { wayToProgram } from "../session/address.ts";
import { toast } from "../settings/parts/messages.ts";
import { WaitingDot } from "../shell/icons.tsx";
import { nameOfTool } from "../workarea/kinds/coding-run.tsx";
import { KIND_WORDS, KindIcon } from "../workarea/kinds/icon.tsx";
import { factsOf, fullName, useFacts } from "../workarea/kinds/kinds.ts";
import { Searchable } from "./data/words.ts";
import type { Own } from "./entries.ts";

/** Again whenever one of them is called something else. */
export function useNamed(programs: readonly Program[]): readonly Program[] {
  const facts = useFacts();
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new one for each version of the names.
  return useMemo(() => [...programs], [programs, facts]);
}

function toEntry({ kind, id, project, run }: Program): Own {
  const name = fullName(factsOf(kind, id));
  const its = readAll("projects").get(project ?? "");
  const [of, branch] = [written(its?.name), written(its?.workspace.branch)];
  const now = run && runWords(run, undefined, Date.now());
  const what = run ? nameOfTool(run.tool) : KIND_WORDS.terminal;
  const where = project === null ? "your home folder" : marked(of);
  const isNamed = name !== what;
  const asks = run?.state === "needs_you";
  return {
    id: `${kind}:${id}`,
    kind: "running",
    of: new Searchable(of),
    label: new Searchable(name),
    synonyms: isNamed ? [new Searchable(what)] : [],
    about: new Searchable(isNamed ? `${what} in ${where}` : `In ${where}`),
    does: "Go to it",
    says: `${what} in ${where}.`,
    itself: (
      <>
        {now !== undefined && <p>{now}.</p>}
        {run && asks && <AskedBy run={run.id} />}
        <p className="note">
          {what} in {where}
          {branch !== "" && `, on the branch ${marked(branch)}`}.
        </p>
      </>
    ),
    mark: asks ? <WaitingDot /> : <KindIcon kind={kind} />,
    now,
    run: () =>
      void wayToProgram(kind, id, project).then(
        (go) => go(),
        (error) => toast({ text: explain(error) }),
      ),
  };
}

/** The one that a row stands for, as things are now. */
export function runningOf(key: string): Own | undefined {
  const [kind = "", id = ""] = key.split(":");
  const program = programOf(kind, id);
  return program && toEntry(program);
}

/** Those that ask come first, and then those that did something last. */
export function runningEntries(programs: readonly Program[]): Own[] {
  const asks = ({ run }: Program) => (run?.state === "needs_you" ? 1 : 0);
  return programs
    .toSorted(
      (a, b) =>
        asks(b) - asks(a) ||
        (b.run?.changed_at ?? 0) - (a.run?.changed_at ?? 0),
    )
    .map(toEntry);
}

/**
 * One that has said nothing about its work has only the name of its tool, and so
 * would all the others. Then it is called like the project that it is in.
 */
const byPlace = (tool: Own): Own =>
  tool.synonyms.length > 0 || !tool.of?.text
    ? tool
    : { ...tool, label: tool.of, about: tool.label };

/**
 * The coding tools alone, for the list before anything is typed. They keep the
 * order of when it was opened. Each one says what it does now, and none moves away
 * from under a finger because another one asks.
 */
export function useTools(programs: readonly Program[]): readonly Own[] {
  const [order] = useState(() => new Map<string, number>());
  return useMemo(() => {
    const tools = runningEntries(programs.filter(({ run }) => run)).map(
      byPlace,
    );
    for (const { id } of tools) if (!order.has(id)) order.set(id, order.size);
    const at = ({ id }: Own) => order.get(id) ?? 0;
    return tools.toSorted((a, b) => at(a) - at(b));
  }, [programs, order]);
}
