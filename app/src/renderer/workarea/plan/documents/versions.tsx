// All versions of a document, the newest first, with what each has changed and the
// way back to it. They are closed until somebody looks for them.

import type {
  Page,
  PlanDocument,
  PlanDocumentText,
  PlanDocumentVersion,
} from "@goober/protocol";
import { useCallback, useEffect, useState } from "react";
import { Writer } from "../../../decisions/answers.tsx";
import { written } from "../../../identifiers/names.tsx";
import { type Answer, useAnswer } from "../../../nav/data/answer.ts";
import { explain } from "../../../nav/data/problems.ts";
import { toast } from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { call } from "../../../shell/engine.ts";
import { setOpened, useOpened } from "../../../tasks/data/opened.ts";
import { momentOf } from "../../../tasks/when.ts";
import { Differences } from "./comparison.tsx";
import { goBackTo } from "./data/changes.ts";
import { compared } from "./data/compared.ts";
import { alone, type Run, runsOf } from "./data/versions.ts";
import { Fold } from "./fold.tsx";
import { markWords, VERSIONS } from "./words.ts";

export function Versions({
  of: document,
  canWrite,
}: {
  of: PlanDocument;
  canWrite: boolean;
}) {
  const { id, version } = document;
  const name = `versions/${id}`;
  const isOpened = useOpened(name);
  // There is nothing to go back to.
  if (version === 1) return null;
  return (
    <section className="doc-versions" aria-label={VERSIONS.title}>
      <Fold
        title={VERSIONS.title}
        count={version}
        isOpened={isOpened}
        toggle={() => setOpened(name, !isOpened)}
      >
        <List id={id} version={version} canWrite={canWrite} />
      </Fold>
    </section>
  );
}

/** As many as the user has asked for. A newer one is on top of them. */
function useVersions(id: string, version: number) {
  const [pages, setPages] = useState(1);
  const [answer, setAnswer] = useState<
    Answer<{ versions: readonly PlanDocumentVersion[]; hasMore: boolean }>
  >({ state: "asking" });
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new version is another list.
  useEffect(() => {
    let isWanted = true;
    const read = async () => {
      const versions: PlanDocumentVersion[] = [];
      let after: number | null = null;
      for (let page = 0; page < pages; page += 1) {
        const found: Page<PlanDocumentVersion> = await call("docs.history", {
          id,
          ...(after === null ? {} : { after }),
        });
        versions.push(...found.items);
        after = found.next;
        if (after === null) break;
      }
      return { versions, hasMore: after !== null };
    };
    read().then(
      (value) => isWanted && setAnswer({ state: "answered", value }),
      (error) =>
        isWanted && setAnswer({ state: "failed", problem: explain(error) }),
    );
    return () => {
      isWanted = false;
    };
  }, [id, version, pages]);
  return { answer, more: () => setPages((pages) => pages + 1) };
}

function List({
  id,
  version,
  canWrite,
}: {
  id: string;
  version: number;
  canWrite: boolean;
}) {
  const { answer, more } = useVersions(id, version);
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  if (answer.state === "asking")
    return <p className="doc-note">{VERSIONS.looking}</p>;
  const { versions, hasMore } = answer.value;
  return (
    <>
      <ol className="doc-rows" reversed>
        {runsOf(versions).map((run) => (
          <One
            // The first of them stays the first when another one joins.
            key={run.from}
            id={id}
            run={run}
            newest={version}
            canWrite={canWrite}
          />
        ))}
      </ol>
      {hasMore && (
        <Button weight="quiet" onClick={more}>
          {VERSIONS.more}
        </Button>
      )}
    </>
  );
}

function One({
  id,
  run: { last, from, all },
  newest,
  canWrite,
  isPart = false,
}: {
  id: string;
  run: Run;
  newest: number;
  canWrite: boolean;
  /** It is in the row of those that were written in one go. */
  isPart?: boolean;
}) {
  const { version, written_by, created_at, restored_from, taken, marks } = last;
  const name = `version/${id}/${from}${isPart ? "/alone" : ""}`;
  const isOpened = useOpened(name);
  const isApart = useOpened(`${name}/each`);
  const { busy, problem, run } = useAction(VERSIONS.notBack);
  const mark = markWords(marks);
  const isNow = version === newest;
  const goBack = () =>
    void run(async () => {
      const back = await goBackTo(id, version, newest);
      toast({
        text: VERSIONS.isBack(version, back.version),
        undo: async () => void (await goBackTo(id, newest, back.version)),
      });
    });
  return (
    <li className="doc-row" data-version={version}>
      <Fold
        title={
          <>
            {VERSIONS.one(from, version)}{" "}
            <span className="doc-facts dotted">
              <span>
                by <Writer of={written_by} first={false} />
                {taken && `, ${VERSIONS.taken}`},{" "}
                {momentOf(created_at, Date.now())}
              </span>
              {restored_from !== null && (
                <span>{VERSIONS.backTo(restored_from)}</span>
              )}
              {mark !== undefined && <span data-mark="">{mark}</span>}
              {isNow && <span>{VERSIONS.now}</span>}
            </span>
          </>
        }
        isOpened={isOpened}
        toggle={() => setOpened(name, !isOpened)}
      >
        <WhatItChanged id={id} before={from - 1} version={version} />
      </Fold>
      {isOpened && !isNow && canWrite && (
        <div className="buttons">
          <Button busy={busy} onClick={goBack}>
            {VERSIONS.goBack}
          </Button>
        </div>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
      {/* None is hidden. The user can have written two of them in two places. */}
      {isOpened && all.length > 1 && (
        <Fold
          title={VERSIONS.each}
          isOpened={isApart}
          toggle={() => setOpened(`${name}/each`, !isApart)}
        >
          <ol className="doc-rows" reversed>
            {all.map((each) => (
              <One
                key={each.version}
                id={id}
                run={alone(each)}
                newest={newest}
                canWrite={canWrite}
                isPart
              />
            ))}
          </ol>
        </Fold>
      )}
    </li>
  );
}

/** `before` is 0 for the first one, which has nothing before it. */
function WhatItChanged({
  id,
  before,
  version,
}: {
  id: string;
  before: number;
  version: number;
}) {
  const ask = useCallback(async () => {
    const read = async (version: number): Promise<PlanDocumentText> =>
      (await call("docs.get", { id, version })).value;
    return Promise.all([
      before === 0 ? undefined : read(before),
      read(version),
    ]);
  }, [id, before, version]);
  const { answer } = useAnswer(ask);
  if (answer.state === "failed") return <Problem>{answer.problem}</Problem>;
  if (answer.state === "asking")
    return <p className="doc-note">{VERSIONS.looking}</p>;
  const [was, is] = answer.value;
  const texts = [was ? written(was.text) : "", written(is.text)] as const;
  return (
    <div className="doc-comparison">
      {was === undefined && <p className="doc-facts">{VERSIONS.first}</p>}
      {was && compared(...texts).length === 0 && (
        <p className="doc-facts">{VERSIONS.same}</p>
      )}
      <Differences
        before={texts[0]}
        now={texts[1]}
        writers={{ before: was?.passages ?? [], now: is.passages }}
      />
    </div>
  );
}
