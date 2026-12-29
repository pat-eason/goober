// A plan document that goes to a coding tool, on the page where the user checks what
// that gets: which one it is, what whoever wrote it had read before, and what is new in
// it since the user has read it. The text itself is below, with the rest: text.tsx.
//
// None of it is chosen here by itself. `UseDocument` is a button, and the other way
// here is the one beside "Edit" of the document.

import type { HandoffPreview, PlanDocumentChanges } from "@goober/protocol";
import { useMemo, useRef, useState } from "react";
import { Name, plainName } from "../identifiers/names.tsx";
import { Button } from "../settings/parts/parts.tsx";
import { DownIcon } from "../shell/icons.tsx";
import { MenuButton } from "../tasks/row.tsx";
import { type Anchor, Menu } from "../workarea/menu.tsx";
import { SIGNS } from "../workarea/plan/documents/comparison.tsx";
import {
  type Shelf,
  useDocument,
} from "../workarea/plan/documents/data/documents.ts";
import { useNews } from "../workarea/plan/documents/data/news.ts";
import { takeDocument } from "./data/handoffs.ts";
import {
  bodyOf,
  endsOf,
  factsOf,
  type NewLine,
  newLines,
} from "./data/new-lines.ts";
import { type Piece, piecesOf } from "./data/pieces.ts";
import { isAllRead } from "./data/reads.ts";
import { Mark, stayAt } from "./draft.tsx";
import { useSeen } from "./seen.ts";
import { DOCUMENT } from "./words.ts";
import "../workarea/plan/documents/documents.css";

/** What the user knows of this version. */
function Known({
  of: { document, since, lines_gone, lines_new },
}: {
  of: PlanDocumentChanges;
}) {
  const { version, read, written_by } = document;
  const news = useNews(document);
  if (since === null)
    return written_by.kind === "user" && news === undefined
      ? DOCUMENT.own
      : DOCUMENT.unread;
  const isRead = since === read;
  if (since === version)
    return isRead ? DOCUMENT.isRead : DOCUMENT.wasHandedOff;
  const before = DOCUMENT.since(since, isRead);
  return lines_gone + lines_new === 0
    ? DOCUMENT.same(before)
    : DOCUMENT.isNew(lines_new, lines_gone, before);
}

type Boxes = readonly (readonly NewLine[])[];

interface Checked {
  pieces: readonly Piece[];
  /** What is new in the document. Empty when all of it is, or nothing. */
  boxes: Boxes;
  /** Whether everything that the user has to know was on the screen. */
  isRead: (read: ReadonlySet<string>) => boolean;
}

/** What there is to read of a preview. */
export function useChecked(shown: HandoffPreview | undefined): Checked {
  return useMemo(() => {
    if (shown === undefined)
      return { pieces: [], boxes: [], isRead: () => true };
    const { text, tasks, document } = shown;
    const isKnown = document !== null && document.since !== null;
    const pieces = piecesOf(
      text,
      tasks.length,
      document === null ? undefined : isKnown ? "read" : "new",
    );
    const said = pieces.find(({ isDocument }) => isDocument);
    const boxes =
      isKnown && said ? newLines(document, bodyOf(said.parts.join(""))) : [];
    const ends = document === null ? [] : [factsOf(document), ...endsOf(boxes)];
    return {
      pieces,
      boxes,
      isRead: (read) =>
        isAllRead(pieces, read) && ends.every((end) => read.has(end)),
    };
  }, [shown]);
}

interface Seeing {
  read: ReadonlySet<string>;
  /** These were on the screen, by their names in new-lines.ts. */
  noteRead: (ends: readonly string[]) => void;
}

/** In the place of where a text is from. */
export function AboutDocument({
  id,
  changes,
  leave,
  read,
  noteRead,
}: Seeing & {
  id: string;
  /** From the preview. Undefined before there is one. */
  changes: PlanDocumentChanges | undefined;
  /** What the user had here before comes back then, or nothing. */
  leave: (() => void) | undefined;
}) {
  const known = useDocument(id);
  const document =
    changes?.document ??
    (typeof known === "object" ? known.document : undefined);
  const facts = changes && factsOf(changes);
  const box = useSeen<HTMLDivElement>(facts, () => {
    if (facts !== undefined) noteRead([facts]);
  });
  if (document === undefined) return null;
  const { title, version, waiting } = document;
  return (
    <div className="handoff-from handoff-notes" ref={box}>
      <p>
        <strong>
          <Name of={title} />
        </strong>
        , {DOCUMENT.version(version)}. {changes && <Known of={changes} />}{" "}
        {leave && (
          <button
            type="button"
            className="plan-link"
            onClick={({ currentTarget }) => {
              leave();
              stayAt(currentTarget);
            }}
          >
            {DOCUMENT.without}
          </button>
        )}
      </p>
      {changes?.title_before && (
        <p>
          {DOCUMENT.title} <Name of={changes.title_before} />.
        </p>
      )}
      {changes && <Mark of={document} />}
      {waiting > 0 && <p data-waits="">{DOCUMENT.waiting(waiting)}</p>}
      {facts !== undefined && (
        <span
          className="handoff-end"
          data-unread={!read.has(facts) || undefined}
        />
      )}
    </div>
  );
}

/** Before the text, for whoever has read the rest of it. */
export function NewInDocument({
  boxes,
  read,
  noteRead,
}: Seeing & { boxes: Boxes }) {
  const [ends, places] = useMemo(() => {
    const ends = endsOf(boxes);
    return [ends, new Map(ends.map((end, at) => [end, at]))];
  }, [boxes]);
  const box = useSeen<HTMLDivElement>(ends, (seen) =>
    noteRead(seen.map((at) => ends[Number(at)] ?? "")),
  );
  if (boxes.length === 0) return null;
  return (
    <div className="handoff-new" ref={box}>
      {boxes.map((lines, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: a place in the text.
        <div key={at} className="doc-lines">
          {lines.map(({ kind, parts }, at) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: the same.
            <div key={at} className="doc-line" data-kind={kind}>
              <span className="doc-sign" aria-hidden="true">
                {SIGNS[kind]}
              </span>
              {kind !== "line" && (
                <span className="unseen">{DOCUMENT[kind]}: </span>
              )}
              <span dir="auto">
                {parts.map(({ text, end }, nth) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: the same.
                  <span key={nth}>
                    {text}
                    {end !== undefined && (
                      <span
                        className="handoff-end"
                        data-end={places.get(end)}
                        data-unread={!read.has(end) || undefined}
                      />
                    )}
                  </span>
                ))}
              </span>
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

/** Nothing without one that has something in it. */
export function UseDocument({
  session,
  documents,
}: {
  session: string;
  /** Those of the plan. */
  documents: Shelf;
}) {
  const [menu, setMenu] = useState<Anchor>();
  const place = useRef<HTMLSpanElement>(null);
  const [only, ...others] = documents;
  if (only === undefined) return null;
  const use = (id: string) => takeDocument(session, id);
  if (others.length === 0)
    return (
      <Button
        title={plainName(only.title)}
        onClick={({ currentTarget }) => {
          use(only.id);
          stayAt(currentTarget);
        }}
      >
        {DOCUMENT.use}
      </Button>
    );
  return (
    <span ref={place}>
      <MenuButton isShown={menu !== undefined} show={setMenu}>
        {DOCUMENT.useOne}
        <DownIcon />
      </MenuButton>
      {menu && (
        <Menu
          at={menu}
          label={DOCUMENT.useOne}
          groups={[
            {
              items: documents.map(({ id, title }) => ({
                id,
                name: plainName(title),
                run: () => {
                  use(id);
                  if (place.current) stayAt(place.current);
                },
              })),
            },
          ]}
          close={() => setMenu(undefined)}
        />
      )}
    </span>
  );
}
