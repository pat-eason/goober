// A document as it is read: the text of a conversation, with the same rules. No
// picture is loaded, nothing in it becomes markup, and each link asks.

import type { PlanDocumentText, Project, Session } from "@goober/protocol";
import { type ReactNode, useId, useLayoutEffect, useMemo, useRef } from "react";
import "../../../highlight/highlight.css";
import "../../../chat/chat.css";
import { AlwaysAsk, LinkQuestion } from "../../../chat/text/link.tsx";
import { Plain, Text } from "../../../chat/text/text.tsx";
import { Name, plainName, written } from "../../../identifiers/names.tsx";
import { Button } from "../../../settings/parts/parts.tsx";
import { setOpened, useOpened } from "../../../tasks/data/opened.ts";
import type { MenuItem } from "../../menu.tsx";
import { useRegistered } from "../parts.ts";
import { copyOf, papers, useDocument, usePaper } from "./data/documents.ts";
import { useNews } from "./data/news.ts";
import { blocksOf, type Head, headsOf } from "./data/outline.ts";
import { Editor } from "./editor.tsx";
import { ReadIt, useLooked } from "./end.tsx";
import { Facts } from "./facts.tsx";
import { Fold } from "./fold.tsx";
import { WhatIsNew } from "./news.tsx";
import { goOnAt, readAt, spotRead, takeSpot } from "./place.ts";
import { Suggestions } from "./suggested.tsx";
import { Versions } from "./versions.tsx";
import { TakeOut, Ways } from "./ways.tsx";
import { DOCUMENTS } from "./words.ts";

interface DocumentProps {
  id: string;
  /** In whose tab this is. */
  session: Session;
  project: Project;
  /** Otherwise nobody can write in it. */
  isOpen: boolean;
  /** On the page of the plan it is below the plan, and else the page is about it. */
  heading: "h2" | "h3";
  /** What else can be done with it. */
  more?: readonly MenuItem[];
  /** Between what is known about it and its text. */
  children?: ReactNode;
}

/** Its text, or the field for that as soon as the user writes in it. */
export function Document(props: DocumentProps) {
  const paper = usePaper(props.id);
  return paper ? (
    <Editor key={paper.key} paper={paper} heading={props.heading} />
  ) : (
    <Reading {...props} />
  );
}

function Reading(props: DocumentProps) {
  const known = useDocument(props.id);
  const { heading: Heading } = props;
  if (typeof known === "object") return <Known {...props} known={known} />;
  return (
    <section className="plan-part doc" aria-label={DOCUMENTS.one}>
      <Heading tabIndex={-1} className="unseen">
        {DOCUMENTS.one}
      </Heading>
      <p className="doc-note" role="status">
        {known === "gone" ? DOCUMENTS.gone : DOCUMENTS.lookingFor}
      </p>
    </section>
  );
}

function Known({
  id,
  known,
  session,
  project,
  isOpen,
  heading: Heading,
  more,
  children,
}: DocumentProps & { known: PlanDocumentText }) {
  const { document } = known;
  const { title, marks, version, plan_session_id } = document;
  const name = useId();
  const shown = useRef<HTMLDivElement>(null);
  const edit = useRef<HTMLButtonElement>(null);
  const text = written(known.text);
  const blocks = useMemo(() => blocksOf(text), [text]);
  const heads = useMemo(() => headsOf(blocks), [blocks]);
  const news = useNews(document);
  useLooked(shown, document);
  // Whoever has just written in it reads on at the same place.
  useLayoutEffect(() => {
    const spot = takeSpot(id);
    if (spot === undefined) return;
    if (shown.current?.firstElementChild)
      readAt(shown.current.firstElementChild, text, spot);
    edit.current?.focus({ preventScroll: true });
  }, [id, text]);
  // Both are above the text, and whoever reads it can be far below.
  const goTo = (what: string) => {
    const it = shown.current?.parentElement?.querySelector<HTMLElement>(what);
    it?.scrollIntoView();
    it?.focus({ preventScroll: true });
  };
  const isArchived = document.state === "archived";
  const canWrite = isOpen && !isArchived;
  const { step } = useRegistered();
  // It is handed off from its own plan, which is where its tasks are.
  const canBuild =
    canWrite && plan_session_id === session.id && text.trim() !== "";
  const write = () => {
    const box = shown.current?.firstElementChild;
    goOnAt({ id, ...(box ? spotRead(box, text) : { line: 0, below: 0 }) });
    papers.begin(id, plan_session_id ?? "", copyOf(known));
  };
  return (
    <section className="plan-part doc" aria-labelledby={name}>
      <header className="doc-head">
        <div>
          <Heading id={name} tabIndex={-1} dir="auto">
            <Name of={title} />
          </Heading>
          <Facts
            of={document}
            goTo={{
              news: news?.before && (() => goTo("[data-news]")),
              waiting: () => goTo("[data-suggestion]"),
            }}
          />
        </div>
        <div className="buttons">
          {canBuild && step?.OfDocument && (
            <step.OfDocument
              document={document}
              session={session}
              project={project}
            />
          )}
          {canWrite && (
            <Button
              ref={edit}
              aria-label={`${DOCUMENTS.edit} ${plainName(title)}`}
              onClick={write}
            >
              {DOCUMENTS.edit}
            </Button>
          )}
          {isArchived && isOpen && <TakeOut of={document} />}
          <Ways of={document} project={project} more={canWrite ? more : []} />
        </div>
      </header>
      {children}
      <Suggestions of={known} canWrite={canWrite} />
      {news?.before && (
        <WhatIsNew
          now={known}
          before={news.before}
          isTaken={news.isTaken}
          canWrite={canWrite}
        />
      )}
      {heads.length > 0 && <Heads id={id} heads={heads} text={shown} />}
      <div className="doc-text" ref={shown}>
        {blocks.length === 0 ? (
          <p className="doc-note">{DOCUMENTS.nothing}</p>
        ) : (
          <LinkQuestion>
            <AlwaysAsk value={marks.read_files || "in a plan"}>
              <Text blocks={blocks} />
            </AlwaysAsk>
          </LinkQuestion>
        )}
      </div>
      {/* All of it is new to whoever never said that they have read any. */}
      {news && document.read === null && <ReadIt id={id} version={version} />}
      <Versions of={document} canWrite={canWrite} />
    </section>
  );
}

/** What a long one has in it, and the way there. */
function Heads({
  id,
  heads,
  text,
}: {
  id: string;
  heads: readonly Head[];
  text: React.RefObject<HTMLDivElement | null>;
}) {
  const what = `headings/${id}`;
  const isOpened = useOpened(what);
  const go = (at: number) => {
    const head = text.current?.firstElementChild?.children[at];
    if (!(head instanceof HTMLElement)) return;
    head.tabIndex = -1;
    head.scrollIntoView();
    head.focus({ preventScroll: true });
  };
  return (
    <nav className="doc-heads" aria-label={DOCUMENTS.headings}>
      <Fold
        title={DOCUMENTS.headings}
        count={heads.length}
        isOpened={isOpened}
        toggle={() => setOpened(what, !isOpened)}
      >
        <ol>
          {heads.map(({ at, depth, words }) => (
            <li key={at} data-depth={Math.min(depth, 3)}>
              <button
                type="button"
                className="plan-link"
                onClick={() => go(at)}
              >
                <bdi>
                  <Plain>{words}</Plain>
                </bdi>
              </button>
            </li>
          ))}
        </ol>
      </Fold>
    </nav>
  );
}
