// Two texts, line by line: what is only in one of them, and what both have around
// that. It says so with a sign and in words as well, and not only with a color.

import { useLayoutEffect, useMemo, useRef } from "react";
import { changedWords } from "../../../files/data/changed-words.ts";
import { lineOf } from "../../../files/data/lines.ts";
import { compared, type Part } from "./data/compared.ts";
import { CONFLICT } from "./words.ts";

const SIGNS = { line: "", added: "+", removed: "\u2212" } as const;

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
  const parts = useMemo(() => compared(before, now), [before, now]);
  const box = useRef<HTMLElement>(null);
  // Whoever wants to see it can be far below.
  useLayoutEffect(() => {
    box.current?.scrollIntoView({ block: "nearest" });
  }, []);
  return (
    <section ref={box} className="doc-comparison" aria-label={CONFLICT.compare}>
      <p className="doc-facts">
        <span>
          {SIGNS.added} {CONFLICT.onlyMine}
        </span>
        <span>
          {SIGNS.removed} {CONFLICT.onlyTheirs(name)}
        </span>
      </p>
      {parts.map((part, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
        <Lines key={at} of={part} name={name} />
      ))}
    </section>
  );
}

function Lines({ of: rows, name }: { of: Part; name: string | undefined }) {
  const words = useMemo(() => changedWords(rows), [rows]);
  return (
    <div className="doc-lines">
      {rows.map(({ kind, text }, at) => {
        if (kind === "part") return null;
        const [shown, left] = lineOf(text, [], words(at));
        return (
          // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
          <div key={at} className="doc-line" data-kind={kind}>
            <span className="doc-sign" aria-hidden="true">
              {SIGNS[kind]}
            </span>
            {kind !== "line" && (
              <span className="unseen">
                {kind === "added"
                  ? CONFLICT.onlyMine
                  : CONFLICT.onlyTheirs(name)}
                :{" "}
              </span>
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
        );
      })}
    </div>
  );
}
