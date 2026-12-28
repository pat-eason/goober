// The plan itself, at the top of its page. With one document its text is right here,
// so that whoever opens the plan reads it. With several there is a line for each.
// Without any there is the way to get one.

import type { PlanDocument, Project, Session } from "@goober/protocol";
import { type ReactNode, useId } from "react";
import { Name } from "../../../identifiers/names.tsx";
import { placeOf } from "../../../nav/places.ts";
import { Button, PlusIcon } from "../../../settings/parts/parts.tsx";
import { setOpened, useOpened } from "../../../tasks/data/opened.ts";
import type { PlanGroupProps, PlanPartProps } from "../parts.ts";
import { showView, viewOfDocument } from "../view.ts";
import { AskForPlan } from "./ask.tsx";
import {
  type Plan,
  papers,
  useHere,
  usePapers,
  useShelf,
} from "./data/documents.ts";
import { Editor } from "./editor.tsx";
import { Facts } from "./facts.tsx";
import { Fold } from "./fold.tsx";
import { keepKeyboard } from "./keyboard.ts";
import { beginAt } from "./place.ts";
import { Document } from "./reading.tsx";
import { Ways } from "./ways.tsx";
import { DOCUMENTS, PLACE } from "./words.ts";
import "./documents.css";

export function DocumentsPanel({
  session,
  project,
  isOpen,
  isBare,
}: PlanPartProps) {
  const here = useHere(project.id, session.id);
  const archive = useHere(project.id, session.id, "archived");
  const written = usePapers().filter(({ plan }) => plan === session.id);
  // Without a text here, the first sentence is about what was put away.
  if (here === undefined || (here.length === 0 && archive === undefined))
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
  const hasArchive = (archive?.length ?? 0) > 0;
  const ask = (own?: (isMain: boolean) => ReactNode) =>
    isOpen && (
      <AskForPlan
        session={session}
        documents={here}
        hasArchive={hasArchive}
        isMain={isBare && !fresh}
        own={own}
      />
    );
  const [only] = others;
  const isOne = others.length === 1 && fresh === undefined;
  return (
    // The keyboard goes on here when what had it is gone.
    <div ref={keepKeyboard} className="docs" tabIndex={-1}>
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
            project={project}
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
            <p className="doc-note">
              {hasArchive ? DOCUMENTS.bare(true) : DOCUMENTS.emptyClosed}
            </p>
          )}
        </section>
      )}
      <Archived project={project} plan={session.id} session={session} />
    </div>
  );
}

/** Out of the way, and there for who looks for one. */
export function Archived({
  project,
  plan,
  session,
}: {
  project: Project;
  plan: Plan | "all";
  /** In whose tab this is. Undefined in the list of everything. */
  session?: Session;
}) {
  const shelf = useShelf(project.id, "archived");
  const documents = shelf?.filter(
    ({ plan_session_id }) => plan === "all" || plan_session_id === plan,
  );
  const name = `archived/${project.id}/${plan}`;
  const isOpened = useOpened(name);
  if (documents === undefined || documents.length === 0) return null;
  return (
    <section className="plan-part doc-archive" aria-label={PLACE.archived}>
      <Fold
        title={PLACE.archived}
        count={documents.length}
        isOpened={isOpened}
        toggle={() => setOpened(name, !isOpened)}
      >
        <Rows
          documents={documents}
          session={session}
          project={project}
          isArchive
        />
      </Fold>
    </section>
  );
}

function Several({
  documents,
  session,
  project,
  begin,
  children,
}: {
  documents: readonly PlanDocument[];
  session: Session;
  project: Project;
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
      <Rows documents={documents} session={session} project={project} />
    </section>
  );
}

/** One line for each, which leads to its text. */
function Rows({
  documents,
  session,
  project,
  isHere = true,
  isArchive = false,
}: {
  documents: readonly PlanDocument[];
  /** In whose plan each is opened. Without one, in its own. */
  session: Session | undefined;
  project: Project;
  isHere?: boolean;
  isArchive?: boolean;
}) {
  return (
    <ul className="doc-rows">
      {documents.map((document) => {
        const { id, title, plan_session_id } = document;
        const plan = session?.id ?? plan_session_id;
        return (
          <li key={id} className="doc-row" data-document={id}>
            <div>
              {plan === null ? (
                <Name of={title} />
              ) : (
                <a
                  className="doc-link"
                  href={placeOf.document(plan, id)}
                  onClick={(event) => {
                    // Another session has its own plan, and that is somewhere else.
                    if (!isHere || session === undefined) return;
                    if (event.metaKey || event.ctrlKey) return;
                    event.preventDefault();
                    showView(session.id, viewOfDocument(id));
                  }}
                >
                  <Name of={title} />
                </a>
              )}
              <Facts of={document} hasSize isArchive={isArchive} />
            </div>
            <Ways of={document} project={project} />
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
      project={project}
      isHere={session === undefined || session.id === here.id}
    />
  );
}
