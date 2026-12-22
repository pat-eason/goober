// Every check of a pull request, the ones that failed first. What went well is one
// line, which can be opened: whoever looks here wants to know what didn't.

import type { PrBucket, PrCheck, PrChecks } from "@goober/protocol";
import { type KeyboardEvent, type ReactNode, useId, useState } from "react";
import { marked } from "../../identifiers/names.tsx";
import { Cut } from "../cut.tsx";
import { InRow } from "../rows.tsx";
import { Host, Out } from "./link.tsx";
import { FoldIcon, MARK_OF, Mark } from "./marks.tsx";
import { isUnusual, saidOf, wayTo } from "./way.ts";
import { inOrder, REQUIRED, resultOf } from "./words.ts";

/** The words after how many there are. */
const FOLDED = { pass: "passed", skipping: "skipped" } as const;
type Folded = keyof typeof FOLDED;
const isFolded = (bucket: PrBucket): bucket is Folded => bucket in FOLDED;

export function Checks({
  checks: { list, more, counts },
  at,
}: {
  checks: PrChecks;
  /** When it was like this: now, or when it was read. */
  at: number;
}) {
  const rows = (some: readonly PrCheck[]) =>
    // Two of them can have the same name, and even the same everything.
    some.map((check, number) => (
      // biome-ignore lint/suspicious/noArrayIndexKey: it has nothing else of its own.
      <Row key={number} check={check} at={at} />
    ));
  const seen = inOrder(list.filter(({ bucket }) => !isFolded(bucket)));
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: the arrows go through what is in it.
    <div className="pr-checks" onKeyDown={onArrow}>
      {seen.length > 0 && <ul aria-label="Checks">{rows(seen)}</ul>}
      {(["pass", "skipping"] as const).map(
        (bucket) =>
          counts[bucket] > 0 && (
            <Fold key={bucket} bucket={bucket} count={counts[bucket]}>
              {rows(list.filter((it) => it.bucket === bucket))}
            </Fold>
          ),
      )}
      {more !== null && <p className="pr-more soft">{more}</p>}
    </div>
  );
}

function Fold({
  bucket,
  count,
  children,
}: {
  bucket: Folded;
  count: number;
  children: ReactNode;
}) {
  const id = useId();
  const [isOpen, setOpen] = useState(false);
  const words = `${count.toLocaleString("en")} ${FOLDED[bucket]}`;
  return (
    <>
      <button
        type="button"
        className="pr-fold"
        aria-expanded={isOpen}
        aria-controls={isOpen ? id : undefined}
        onClick={() => setOpen(!isOpen)}
      >
        <Mark of={MARK_OF[bucket]} />
        {words}
        <FoldIcon />
      </button>
      {isOpen && (
        <ul id={id} aria-label={words}>
          {children}
        </ul>
      )}
    </>
  );
}

function Row({ check, at }: { check: PrCheck; at: number }) {
  const { bucket, required } = check;
  const name = marked(check.name) || "A check without a name";
  const result = resultOf(check, at);
  const needed = REQUIRED[required];
  // What others wrote comes after what Goober says, so it can't pass for that.
  const workflow = marked(check.workflow);
  // Where it went well it would only say that again.
  const description = isFolded(bucket) ? "" : marked(check.description);
  const way = wayTo(check.link);
  const elsewhere = way && isUnusual(way) ? way.host : "";
  const inside = (
    <InRow said={[name, result, needed, workflow, description, saidOf(way)]}>
      <Mark of={MARK_OF[bucket]} />
      <span className="pr-name">
        <Cut of={name} />
      </span>
      {way && <Host way={way} />}
      <span className="pr-about soft">
        <span>{result}</span>
        {needed && <span>{needed}</span>}
        {workflow !== "" && <bdi className="pr-theirs">{workflow}</bdi>}
      </span>
      {(elsewhere || description) && (
        <span className="pr-about soft">
          {elsewhere && <span className="pr-theirs">{elsewhere}</span>}
          {description && <Cut of={description} />}
        </span>
      )}
    </InRow>
  );
  return (
    <li>
      {way ? (
        <Out way={way} className="pr-row">
          {inside}
        </Out>
      ) : (
        <div className="pr-row">{inside}</div>
      )}
    </li>
  );
}

/** Up and down through everything that can be opened, as in the other lists. */
function onArrow(event: KeyboardEvent<HTMLElement>): void {
  const { key, currentTarget } = event;
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const all = [...currentTarget.querySelectorAll<HTMLElement>("a, button")];
  const at = all.indexOf(document.activeElement as HTMLElement);
  const ways: Record<string, HTMLElement | undefined> = {
    ArrowUp: all[at - 1],
    ArrowDown: all[at + 1],
    Home: all[0],
    End: all.at(-1),
  };
  if (!(key in ways)) return;
  event.preventDefault();
  ways[key]?.focus();
}
