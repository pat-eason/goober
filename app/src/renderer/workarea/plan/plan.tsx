// The plan of a session: one page with everything that is to be done or decided in
// it, one part below the other. The same tab can show everything in the project
// instead, or what the plan leads to. That is a way there and a way back, and no
// choice between views.

import type { Project, Session } from "@goober/protocol";
import {
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";
import { filesIn } from "../../chat/files.ts";
import { Files } from "../../chat/text/text.tsx";
import { setSessionState } from "../../nav/data/workspace.ts";
import { DOC, placeOf, RUN } from "../../nav/places.ts";
import {
  Button,
  ButtonLink,
  Problem,
  useAction,
} from "../../settings/parts/parts.tsx";
import { Everything } from "./everything.tsx";
import {
  type Covers,
  type PlanPart,
  type PlanPartProps,
  useRegistered,
} from "./parts.ts";
import { together } from "./together.ts";
import { openedIn, scrolled, showView, usePlanView } from "./view.ts";
import { type Counted, coversElsewhere, coversHere } from "./words.ts";
import "./plan.css";

interface PlanProps {
  session: Session;
  project: Project;
}

export function PlanTab({ session, project }: PlanProps) {
  const { parts, step } = useRegistered();
  const { id } = session;
  const chosen = usePlanView(id);
  const view = chosen === "handoff" && step === undefined ? "page" : chosen;
  const isOpen = session.state === "open" && project.state === "open";
  const back = () => showView(id, "page");
  const covers = useCovers(parts, project.id, id);
  const files = useMemo(
    () => filesIn({ session: id }, project.id, { kind: "plan", ref: id }),
    [id, project.id],
  );
  const builds = useBuilds(parts, project.id, id);
  // Until that is known no button is the main one, or it would change its color.
  const isKnown = builds !== undefined;
  const isBare = isKnown && builds.every((what) => what === "no");
  const opened = openedIn(view);
  const Opened = parts.find((part) => part.Opened)?.Opened;
  const page = (
    <Sheet session={id} view={view}>
      {view === "everything" && (
        <Everything
          session={session}
          project={project}
          parts={parts}
          back={back}
        />
      )}
      {view === "handoff" && step && (
        <step.Panel session={session} project={project} back={back} />
      )}
      {opened?.what === DOC && Opened && (
        <Opened
          key={opened.id}
          id={opened.id}
          session={session}
          project={project}
          back={back}
        />
      )}
      {opened?.what === RUN && step?.Asked && (
        <step.Asked
          key={opened.id}
          run={opened.id}
          session={session}
          project={project}
          back={back}
        />
      )}
      {view === "page" && (
        <>
          <header className="plan-header">
            {/* Whose it is stands in the tab and in the way here. */}
            <h2 tabIndex={-1}>Plan</h2>
            <Coverage session={id} covers={covers} />
            {step?.AtWork && <step.AtWork session={session} />}
            {!isOpen && <Closed session={session} project={project} />}
            {step && isOpen && !builds?.includes("there") && (
              <step.Action
                session={session}
                project={project}
                isMain={isKnown && !isBare}
                go={() => showView(id, "handoff")}
              />
            )}
          </header>
          {parts.map((part, at) => (
            <Part
              key={part.id}
              part={part}
              count={covers[at]?.covers.here}
              session={session}
              project={project}
              isOpen={isOpen}
              isBare={isBare}
            />
          ))}
          {step?.Started && (
            <step.Started session={session} project={project} />
          )}
        </>
      )}
    </Sheet>
  );
  return <Files value={files}>{page}</Files>;
}

/**
 * What the tab shows, as far down as it was read before. When the user has gone
 * from one state of the tab to another, what they clicked on is gone with the
 * first one, and the keyboard goes on at the heading.
 */
function Sheet({
  session,
  view,
  children,
}: {
  session: string;
  view: string;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const at = `${session}/${view}`;
  useLayoutEffect(() => {
    if (box.current) box.current.scrollTop = scrolled.get(at) ?? 0;
  }, [at]);
  const before = useRef(at);
  useEffect(() => {
    if (before.current === at) return;
    before.current = at;
    const { activeElement: now } = document;
    if (now === null || now === document.body)
      box.current?.querySelector("h2")?.focus({ preventScroll: true });
  }, [at]);
  return (
    <div
      ref={box}
      className="plan"
      onScroll={({ currentTarget }) =>
        scrolled.set(at, currentTarget.scrollTop)
      }
    >
      <div className="plan-page">{children}</div>
    </div>
  );
}

function Part({
  part: { label, hasHeadings, Head, Panel },
  count,
  ...props
}: PlanPartProps & { part: PlanPart; count: number | undefined }) {
  const heading = useId();
  if (hasHeadings) return <Panel {...props} />;
  return (
    <section className="plan-part" aria-labelledby={heading}>
      <header className="plan-part-head">
        <h3 id={heading}>
          {label}
          {count !== undefined && count > 0 && (
            <span className="plan-count"> {count.toLocaleString("en")}</span>
          )}
        </h3>
        {Head && <Head {...props} />}
      </header>
      <Panel {...props} />
    </section>
  );
}

/** What this page has in it, and what the project has elsewhere. */
function Coverage({
  session,
  covers,
}: {
  session: string;
  covers: readonly Counted[];
}) {
  const here = coversHere(covers);
  const elsewhere = coversElsewhere(covers);
  if (here === undefined && elsewhere === undefined) return null;
  return (
    <p className="plan-covers">
      {here} {elsewhere}{" "}
      {elsewhere !== undefined && (
        <button
          type="button"
          className="plan-link"
          onClick={() => showView(session, "everything")}
        >
          Everything in this project
        </button>
      )}
    </p>
  );
}

/** What each part says, once all of them have said something. */
function useCovers(
  parts: readonly PlanPart[],
  project: string,
  session: string,
): readonly Counted[] {
  const all = useMemo(
    () => together(parts.map((part) => part.covers(project, session))),
    [parts, project, session],
  );
  const covers = useSyncExternalStore(all.watch, all.now);
  if (covers === undefined) return [];
  return parts.map(({ nouns }, at) => ({
    nouns,
    covers: covers[at] as Covers,
  }));
}

/** What can be built of each part that has such a thing. Undefined until it is known. */
function useBuilds(
  parts: readonly PlanPart[],
  project: string,
  session: string,
): readonly ("no" | "yes" | "there")[] | undefined {
  const all = useMemo(
    () =>
      together(
        parts.flatMap(({ canBuild }) => canBuild?.(project, session) ?? []),
      ),
    [parts, project, session],
  );
  return useSyncExternalStore(all.watch, all.now);
}

function Closed({ session, project }: PlanProps) {
  const { busy, problem, run } = useAction();
  if (project.state !== "open")
    return (
      <div className="plan-closed">
        <p>The project is closed, so its plans can only be read.</p>
        <ButtonLink href={placeOf.projectSettings(project.id)}>
          Project settings
        </ButtonLink>
      </div>
    );
  return (
    <div className="plan-closed">
      <p>
        This session is closed. You can read its plan and move what is in it to
        another session.
      </p>
      <Button
        busy={busy}
        onClick={() => void run(() => setSessionState(session.id, "open"))}
      >
        Open the session to change this plan
      </Button>
      {problem !== undefined && <Problem>{problem}</Problem>}
    </div>
  );
}
