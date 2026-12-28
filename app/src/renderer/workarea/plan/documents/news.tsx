// What is new in a document, above its text. With "Mark as read" at its end the user
// says that they know it.

import type { PlanDocumentText } from "@goober/protocol";
import { useMemo } from "react";
import { Name, written } from "../../../identifiers/names.tsx";
import { toast } from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { setOpened, useOpened } from "../../../tasks/data/opened.ts";
import { Differences } from "./comparison.tsx";
import { goBackTo } from "./data/changes.ts";
import { compared } from "./data/compared.ts";
import type { News } from "./data/news.ts";
import { ReadIt } from "./end.tsx";
import { Fold } from "./fold.tsx";
import { NEWS, VERSIONS } from "./words.ts";

/** How many lines are only in one of them. */
export function countsOf(
  before: string,
  now: string,
): { added: number; removed: number } {
  const rows = compared(before, now).flat();
  const count = (kind: string) =>
    rows.filter((row) => row.kind === kind).length;
  return { added: count("added"), removed: count("removed") };
}

export function WhatIsNew({
  now,
  before,
  isTaken,
  canWrite,
}: {
  now: PlanDocumentText;
  before: PlanDocumentText;
  isTaken: News["isTaken"];
  canWrite: boolean;
}) {
  const { document } = now;
  const { id, version, read } = document;
  const since = before.version.version;
  const [was, is] = [written(before.text), written(now.text)];
  const counts = useMemo(() => countsOf(was, is), [was, is]);
  const isSame = counts.added + counts.removed === 0;
  // It is open unless the user has put it away, or knows all of it from taking it.
  const name = `news/${id}/${version}`;
  const isTurned = useOpened(name);
  const isOpened = isTurned === isTaken;
  const { busy, problem, run } = useAction(VERSIONS.notBack);
  const takeBack = () =>
    void run(async () => {
      const back = await goBackTo(id, since, version);
      toast({
        text: VERSIONS.isBack(since, back.version),
        undo: async () => void (await goBackTo(id, version, back.version)),
      });
    });
  const titleWas = written(before.version.title);
  return (
    <section
      className="doc-news"
      tabIndex={-1}
      aria-label={NEWS.since(since)}
      data-news=""
    >
      <Fold
        title={read === null ? NEWS.first : NEWS.since(since)}
        isOpened={isOpened}
        toggle={() => setOpened(name, !isTurned)}
      >
        <div className="doc-comparison">
          <p className="doc-facts">
            {isSame
              ? NEWS.same(since)
              : NEWS.counts(counts.added, counts.removed)}
          </p>
          {titleWas !== written(document.title) && (
            <p className="doc-facts">
              {NEWS.title}&nbsp;
              <Name of={before.version.title} />
            </p>
          )}
          <Differences
            before={was}
            now={is}
            writers={{ before: before.passages, now: now.passages }}
          />
          {read !== null && <ReadIt id={id} version={version} />}
          {canWrite &&
            since === version - 1 &&
            document.written_by.kind !== "user" && (
              <div className="buttons">
                <Button weight="quiet" busy={busy} onClick={takeBack}>
                  {NEWS.back}
                </Button>
              </div>
            )}
          {problem !== undefined && <Problem>{problem}</Problem>}
        </div>
      </Fold>
    </section>
  );
}
