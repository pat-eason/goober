// Two texts, line by line: what is only in one of them, and what both have around
// that. It says so with a sign and in words as well, and not only with a color.

import type { DecisionWriter, PlanDocumentPassage } from "@goober/protocol";
import { type ReactNode, useLayoutEffect, useMemo, useRef } from "react";
import { Writer } from "../../../decisions/answers.tsx";
import { changedWords } from "../../../files/data/changed-words.ts";
import { lineOf, type Row } from "../../../files/data/lines.ts";
import { compared, type Part } from "./data/compared.ts";
import { CONFLICT, WHOSE } from "./words.ts";

export const SIGNS = { line: "", added: "+", removed: "\u2212" } as const;

interface Said {
  added: string;
  removed: string;
}

/** Who wrote what, in each of the two texts. */
interface Writers {
  before: readonly PlanDocumentPassage[];
  now: readonly PlanDocumentPassage[];
}

/** `before` is what somebody else wrote, and `now` is what the user did. */
export function Comparison({
  before,
  now,
  name,
}: {
  before: string;
  now: string;
  /** Of the agent whose text the other one is. */
  name: string | undefined;
}) {
  const box = useRef<HTMLElement>(null);
  // Whoever wants to see it can be far below.
  useLayoutEffect(() => {
    box.current?.scrollIntoView({ block: "nearest" });
  }, []);
  const said = { added: CONFLICT.onlyMine, removed: CONFLICT.onlyTheirs(name) };
  return (
    <section ref={box} className="doc-comparison" aria-label={CONFLICT.compare}>
      <Legend of={said} />
      <Differences before={before} now={now} said={said} />
    </section>
  );
}

/** What the two signs mean. */
export function Legend({ of: { added, removed } }: { of: Said }) {
  return (
    <p className="doc-facts dotted">
      <span>
        {SIGNS.added} {added}
      </span>
      <span>
        {SIGNS.removed} {removed}
      </span>
    </p>
  );
}

/** Only what isn't the same in both. */
export function Differences({
  before,
  now,
  said,
  writers,
}: {
  before: string;
  now: string;
  /** Said before each line. With `writers` that stands above the lines. */
  said?: Said;
  writers?: Writers;
}) {
  const parts = useMemo(() => compared(before, now), [before, now]);
  return parts.map((part, at) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
    <Lines key={at} of={part} said={said} writers={writers} />
  ));
}

function Lines({
  of: rows,
  said,
  writers,
}: {
  of: Part;
  said: Said | undefined;
  writers: Writers | undefined;
}) {
  const words = useMemo(() => changedWords(rows), [rows]);
  let last: string | undefined;
  return (
    <div className="doc-lines">
      {rows.map((row, at) => {
        const { kind, text } = row;
        if (kind === "part") return null;
        const [shown, left] = lineOf(text, [], words(at));
        const wrote = writers && passageOf(row, writers);
        const whose = wrote && keyOf(kind, wrote);
        const isOther = whose !== last;
        last = whose;
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
          <div key={at}>
            {isOther && wrote && <Whose kind={kind} of={wrote} />}
            <div className="doc-line" data-kind={kind}>
              <span className="doc-sign" aria-hidden="true">
                {SIGNS[kind]}
              </span>
              {kind !== "line" && said && (
                <span className="unseen">{said[kind]}: </span>
              )}
              <span dir="auto">
                {shown.map(({ text, isChanged }, at) =>
                  isChanged ? (
                    // biome-ignore lint/suspicious/noArrayIndexKey: as above.
                    <mark key={at}>{text}</mark>
                  ) : (
                    text
                  ),
                )}
                {left > 0 && "\u2026"}
              </span>
            </div>
          </div>
        );
      })}
    </div>
  );
}

/** Undefined for a line that both have. */
function passageOf(
  { kind, number }: Row,
  { before, now }: Writers,
): PlanDocumentPassage | undefined {
  if (kind !== "added" && kind !== "removed") return undefined;
  const passages = kind === "added" ? now : before;
  return passages.find(
    ({ from_line, lines }) => number >= from_line && number < from_line + lines,
  );
}

const keyOf = (
  kind: string,
  { written_by, taken }: PlanDocumentPassage,
): string => `${kind} ${writerKey(written_by)} ${taken}`;

const writerKey = ({ kind, agent_id, pairing_id }: DecisionWriter): string =>
  `${kind} ${agent_id ?? pairing_id ?? ""}`;

function Whose({
  kind,
  of: { written_by, taken },
}: {
  kind: Row["kind"];
  of: PlanDocumentPassage;
}): ReactNode {
  return (
    <p className="doc-whose" data-kind={kind}>
      {kind === "added" ? WHOSE.added : WHOSE.removed}{" "}
      <Writer of={written_by} first={false} />
      {taken && WHOSE.taken}
    </p>
  );
}
