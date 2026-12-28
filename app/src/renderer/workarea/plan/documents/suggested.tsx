// What somebody else would like to change in the text. It waits because it touches
// what the user wrote. The lines that would go and those that would come are there
// before the buttons, and nothing in the text is different until the user takes it.

import type { PlanDocumentProposal, PlanDocumentText } from "@goober/protocol";
import { useId } from "react";
import { Writer } from "../../../decisions/answers.tsx";
import { written } from "../../../identifiers/names.tsx";
import { hasCode } from "../../../nav/data/problems.ts";
import { WHY_THAT_MATTERS } from "../../../reading/words.ts";
import { announce, toast } from "../../../settings/parts/messages.ts";
import { Button, Problem, useAction } from "../../../settings/parts/parts.tsx";
import { momentOf } from "../../../tasks/when.ts";
import { Differences, Legend } from "./comparison.tsx";
import { goBackTo, leave, take } from "./data/changes.ts";
import { withEdits } from "./data/edits.ts";
import { markWords, SUGGESTED } from "./words.ts";

const SAID = { added: SUGGESTED.added, removed: SUGGESTED.removed };

export function Suggestions({
  of,
  canWrite,
}: {
  of: PlanDocumentText;
  canWrite: boolean;
}) {
  return of.proposals.map((proposal) => (
    <Suggestion
      key={proposal.id}
      of={of}
      proposal={proposal}
      canWrite={canWrite}
    />
  ));
}

function Suggestion({
  of,
  proposal,
  canWrite,
}: {
  of: PlanDocumentText;
  proposal: PlanDocumentProposal;
  canWrite: boolean;
}) {
  const { id, written_by, created_at, marks, edits, fits } = proposal;
  const { id: document, version } = of.document;
  const text = written(of.text);
  const made = fits ? withEdits(text, edits) : undefined;
  const { busy, problem, run } = useAction(SUGGESTED.notTaken);
  const title = useId();
  const mark = markWords(marks);
  const accept = () =>
    void run(async () => {
      try {
        const now = await take(document, id);
        toast({
          text: SUGGESTED.took(now.version),
          undo: async () =>
            void (await goBackTo(document, version, now.version)),
        });
      } catch (error) {
        // With it goes the place where this could be said.
        if (!hasCode(error, "proposal_stale")) throw error;
        toast({ text: SUGGESTED.over });
      }
    });
  const refuse = () =>
    void run(async () => {
      await leave(id);
      announce(SUGGESTED.left);
    });
  return (
    <section
      className="doc-comparison doc-suggestion"
      aria-labelledby={title}
      data-suggestion={id}
      tabIndex={-1}
    >
      <div>
        <strong id={title}>
          <Writer of={written_by} /> {SUGGESTED.title}
        </strong>
        <p className="doc-facts dotted">
          <span>{momentOf(created_at, Date.now())}</span>
          {mark !== undefined && (
            <span data-mark="" title={WHY_THAT_MATTERS}>
              {mark}
            </span>
          )}
        </p>
      </div>
      <p>
        {!fits
          ? SUGGESTED.over
          : written_by.kind === "outside"
            ? SUGGESTED.outside
            : SUGGESTED.yours}
      </p>
      <Legend of={SAID} />
      {made === undefined ? (
        edits.map(({ old, new: now }, at) => (
          <Differences
            // biome-ignore lint/suspicious/noArrayIndexKey: they never change.
            key={at}
            before={old ?? ""}
            now={now}
            said={SAID}
          />
        ))
      ) : (
        <Differences before={text} now={made} said={SAID} />
      )}
      {canWrite && (
        <div className="buttons">
          {fits && (
            <Button busy={busy} aria-describedby={title} onClick={accept}>
              {SUGGESTED.take}
            </Button>
          )}
          <Button
            weight="quiet"
            busy={busy}
            aria-describedby={title}
            onClick={refuse}
          >
            {SUGGESTED.leave}
          </Button>
        </div>
      )}
      {problem !== undefined && <Problem>{problem}</Problem>}
    </section>
  );
}
