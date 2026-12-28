// A document as it is read: the text of a conversation, with the same rules. No
// picture is loaded, nothing in it becomes markup, and each link asks.

import type { Project, Session } from "@goober/protocol";
import {
  type ReactNode,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import "../../../highlight/highlight.css";
import "../../../chat/chat.css";
import { filesIn } from "../../../chat/files.ts";
import { AlwaysAsk, LinkQuestion } from "../../../chat/text/link.tsx";
import { Files, Plain, Text } from "../../../chat/text/text.tsx";
import { Name, plainName, written } from "../../../identifiers/names.tsx";
import { Button } from "../../../settings/parts/parts.tsx";
import { DownIcon, MoreIcon } from "../../../shell/icons.tsx";
import { setOpened, useOpened } from "../../../tasks/data/opened.ts";
import { MenuButton } from "../../../tasks/row.tsx";
import { type Anchor, Menu, type MenuItem } from "../../menu.tsx";
import { copyOf, papers, useDocument, usePaper } from "./data/documents.ts";
import { blocksOf, type Head, headsOf } from "./data/outline.ts";
import { Editor } from "./editor.tsx";
import { Facts } from "./facts.tsx";
import { goOnAt, readAt, spotRead, takeSpot } from "./place.ts";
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

function Reading({
  id,
  session,
  project,
  isOpen,
  heading: Heading,
  more = [],
  children,
}: DocumentProps) {
  const known = useDocument(id);
  const name = useId();
  const shown = useRef<HTMLDivElement>(null);
  const edit = useRef<HTMLButtonElement>(null);
  const files = useMemo(
    () =>
      filesIn({ session: session.id }, project.id, {
        kind: "plan",
        ref: session.id,
      }),
    [session.id, project.id],
  );
  const text = typeof known === "object" ? written(known.text) : "";
  const blocks = useMemo(() => blocksOf(text), [text]);
  const heads = useMemo(() => headsOf(blocks), [blocks]);
  const isKnown = typeof known === "object";
  // Whoever has just written in it reads on at the same place.
  useLayoutEffect(() => {
    if (!isKnown) return;
    const spot = takeSpot(id);
    if (spot === undefined) return;
    if (shown.current?.firstElementChild)
      readAt(shown.current.firstElementChild, text, spot);
    edit.current?.focus({ preventScroll: true });
  }, [isKnown, id, text]);
  if (!isKnown)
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
  const { document } = known;
  const { title, marks, plan_session_id } = document;
  const canWrite = isOpen && document.state === "active";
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
          <Facts of={document} />
        </div>
        <div className="buttons">
          {canWrite && (
            <Button
              ref={edit}
              aria-label={`${DOCUMENTS.edit} ${plainName(title)}`}
              onClick={write}
            >
              {DOCUMENTS.edit}
            </Button>
          )}
          {canWrite && more.length > 0 && <More items={more} />}
        </div>
      </header>
      {children}
      {heads.length > 0 && <Heads id={id} heads={heads} text={shown} />}
      <div className="doc-text" ref={shown}>
        {blocks.length === 0 ? (
          <p className="doc-note">{DOCUMENTS.nothing}</p>
        ) : (
          <Files value={files}>
            <LinkQuestion>
              <AlwaysAsk
                value={marks.read_files || marks.read_web || marks.outside}
              >
                <Text blocks={blocks} />
              </AlwaysAsk>
            </LinkQuestion>
          </Files>
        )}
      </div>
    </section>
  );
}

function More({ items }: { items: readonly MenuItem[] }) {
  const [at, setAt] = useState<Anchor>();
  return (
    <>
      <MenuButton
        aria-label={DOCUMENTS.more}
        title={DOCUMENTS.more}
        isShown={at !== undefined}
        show={setAt}
      >
        <MoreIcon />
      </MenuButton>
      {at && (
        <Menu
          at={at}
          label={DOCUMENTS.more}
          groups={[{ items }]}
          close={() => setAt(undefined)}
        />
      )}
    </>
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
  const list = useId();
  const go = (at: number) => {
    const head = text.current?.firstElementChild?.children[at];
    if (!(head instanceof HTMLElement)) return;
    head.tabIndex = -1;
    head.scrollIntoView();
    head.focus({ preventScroll: true });
  };
  return (
    <nav className="doc-heads" aria-label={DOCUMENTS.headings}>
      <button
        type="button"
        className="task-open tasks-fold"
        aria-expanded={isOpened}
        aria-controls={isOpened ? list : undefined}
        onClick={() => setOpened(what, !isOpened)}
      >
        <DownIcon />
        {DOCUMENTS.headings}{" "}
        <span className="plan-count">{heads.length.toLocaleString("en")}</span>
      </button>
      {isOpened && (
        <ol id={list}>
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
      )}
    </nav>
  );
}
