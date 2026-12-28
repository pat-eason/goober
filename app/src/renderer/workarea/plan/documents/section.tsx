// The plan itself, at the top of its page. With one document its text is right here,
// so that whoever opens the plan reads it. With several there is a line for each.
// Without any there is the way to get one.

import type { PlanDocument, Session } from "@goober/protocol";
import {
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useRef,
} from "react";
import { Name } from "../../../identifiers/names.tsx";
import { placeOf } from "../../../nav/places.ts";
import { Button, PlusIcon } from "../../../settings/parts/parts.tsx";
import type { PlanGroupProps, PlanPartProps } from "../parts.ts";
import { showView, viewOfDocument } from "../view.ts";
import { AskForPlan } from "./ask.tsx";
import { papers, useHere, usePapers } from "./data/documents.ts";
import { Editor } from "./editor.tsx";
import { Facts } from "./facts.tsx";
import { beginAt } from "./place.ts";
import { Document } from "./reading.tsx";
import { DOCUMENTS } from "./words.ts";
import "./documents.css";

export function DocumentsPanel({
  session,
  project,
  isOpen,
  isBare,
}: PlanPartProps) {
  const here = useHere(project.id, session.id);
  const written = usePapers().filter(({ plan }) => plan === session.id);
  const box = useRef<HTMLDivElement>(null);
  useKeyboard(box);
  if (here === undefined)
    return (
      <section className="plan-part doc" aria-label={DOCUMENTS.one}>
        <p className="doc-note">{DOCUMENTS.looking}</p>
      </section>
    );
  const fresh = written.find(({ isNew }) => isNew);
  // It was put away or moved while the user was writing in it.
  const strays = written.filter(
    ({ id, isNew }) => !isNew && !here.some((it) => it.id === id),
  );
  const others = here.filter(({ id }) => id !== fresh?.id);
  const begin = () => {
    const { key } = papers.beginNew(session.id);
    beginAt(key, here.length === 0 ? "text" : "title");
  };
  const ask = (own?: (isMain: boolean) => ReactNode) =>
    isOpen && (
      <AskForPlan
        session={session}
        documents={here}
        isMain={isBare && !fresh}
        own={own}
      />
    );
  const [only] = others;
  const isOne = others.length === 1 && fresh === undefined;
  return (
    // The keyboard goes on here when what had it is gone.
    <div ref={box} className="docs" tabIndex={-1}>
      {strays.map((paper) => (
        <Editor key={paper.key} paper={paper} heading="h3" />
      ))}
      {isOne && only ? (
        <Document
          key={only.id}
          id={only.id}
          session={session}
          project={project}
          isOpen={isOpen}
          heading="h3"
          more={[
            {
              id: "new",
              name: DOCUMENTS.add,
              icon: <PlusIcon />,
              run: begin,
            },
          ]}
        >
          {ask()}
        </Document>
      ) : (
        others.length > 0 && (
          <Several
            documents={others}
            session={session}
            begin={isOpen && fresh === undefined ? begin : undefined}
          >
            {ask()}
          </Several>
        )
      )}
      {fresh && <Editor key={fresh.key} paper={fresh} heading="h3" />}
      {others.length === 0 && !fresh && (
        <section className="plan-part doc" aria-label={DOCUMENTS.one}>
          {isOpen ? (
            ask((isMain) => (
              <Button weight={isMain ? "main" : "second"} onClick={begin}>
                {DOCUMENTS.own}
              </Button>
            ))
          ) : (
            <p className="doc-note">{DOCUMENTS.emptyClosed}</p>
          )}
        </section>
      )}
    </div>
  );
}

function Several({
  documents,
  session,
  begin,
  children,
}: {
  documents: readonly PlanDocument[];
  session: Session;
  begin: (() => void) | undefined;
  children: ReactNode;
}) {
  const heading = useId();
  return (
    <section className="plan-part" aria-labelledby={heading}>
      <header className="plan-part-head">
        <h3 id={heading}>
          {DOCUMENTS.title}{" "}
          <span className="plan-count">
            {documents.length.toLocaleString("en")}
          </span>
        </h3>
        {begin && (
          <Button weight="quiet" onClick={begin}>
            <PlusIcon />
            {DOCUMENTS.add}
          </Button>
        )}
      </header>
      {children}
      <Rows documents={documents} session={session} />
    </section>
  );
}

/** One line for each, which leads to its text. */
function Rows({
  documents,
  session,
  isHere = true,
}: {
  documents: readonly PlanDocument[];
  /** In whose plan it is opened. */
  session: Session;
  isHere?: boolean;
}) {
  return (
    <ul className="doc-rows">
      {documents.map((document) => {
        const { id, title } = document;
        return (
          <li key={id} className="doc-row" data-document={id}>
            <a
              className="doc-link"
              href={placeOf.document(session.id, id)}
              onClick={(event) => {
                // Another session has its own plan, and that is somewhere else.
                if (!isHere || event.metaKey || event.ctrlKey) return;
                event.preventDefault();
                showView(session.id, viewOfDocument(id));
              }}
            >
              <Name of={title} />
            </a>
            <Facts of={document} hasSize />
          </li>
        );
      })}
    </ul>
  );
}

/** Those of one plan, in the list of everything in the project. */
export function DocumentsGroup({ project, session, here }: PlanGroupProps) {
  const documents = useHere(project.id, session?.id ?? null);
  if (documents === undefined) return null;
  return (
    <Rows
      documents={documents}
      session={session ?? here}
      isHere={session === undefined || session.id === here.id}
    />
  );
}

/**
 * What had the keyboard can go away without a click on something else: the button
 * that asked, and then what said that somebody is writing.
 */
function useKeyboard(box: RefObject<HTMLElement | null>): void {
  const wasHere = useRef(false);
  useEffect(() => {
    const it = box.current;
    if (it === null) return;
    const came = () => {
      wasHere.current = true;
    };
    const left = ({ target }: FocusEvent) => {
      wasHere.current = target instanceof Element && !target.checkVisibility();
    };
    it.addEventListener("focusin", came);
    it.addEventListener("focusout", left);
    return () => {
      it.removeEventListener("focusin", came);
      it.removeEventListener("focusout", left);
    };
  });
  useEffect(() => {
    if (!wasHere.current || document.activeElement !== document.body) return;
    box.current?.focus({ preventScroll: true });
  });
}
