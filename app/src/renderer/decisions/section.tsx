// The decisions of one plan: what waits for the user, then what they have decided,
// and below that what counts for nobody any more. Each is one line until somebody
// opens it, so that a plan with twenty of them can still be read.

import type { Decision, Project, Session } from "@goober/protocol";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { written } from "../identifiers/names.tsx";
import { placeOf } from "../nav/places.ts";
import { announce, keepFocus, toast } from "../settings/parts/messages.ts";
import {
  Button,
  PlusIcon,
  Problem,
  useAction,
} from "../settings/parts/parts.tsx";
import { MoreIcon } from "../shell/icons.tsx";
import { planName } from "../tasks/data/move.ts";
import { useOpened } from "../tasks/data/opened.ts";
import { canMove, MoveMenu, usePlaces } from "../tasks/move-menu.tsx";
import { Fold } from "../tasks/past.tsx";
import { MenuButton } from "../tasks/row.tsx";
import { MOVE } from "../tasks/words.ts";
import { type Anchor, Menu } from "../workarea/menu.tsx";
import type { PlanPartProps } from "../workarea/plan/parts.ts";
import { DecisionCard } from "./card.tsx";
import {
  drop,
  isThere,
  keep,
  moveTo,
  type Plan,
  planIn,
  reopen,
  useBoard,
  useDropped,
} from "./data/decisions.ts";
import { beginEdit, beginNew, newIn, useDrafts } from "./data/drafts.ts";
import { EditForm, NewForm, Stray } from "./form.tsx";
import { isThereNow, useWanted } from "./way.ts";
import {
  ASIDE,
  DECISIONS,
  DONE,
  DROPPED,
  FORM,
  MOVED,
  nameOf,
  STALE,
  WAYS,
} from "./words.ts";
import "./decisions.css";

/** Beside the heading. */
export function AddDecision({ session, isOpen }: PlanPartProps) {
  const isWriting = useDrafts().has(newIn(session.id));
  if (!isOpen) return null;
  return (
    <Button
      weight="quiet"
      data-add-decision=""
      disabled={isWriting}
      onClick={() => beginNew(session.id)}
    >
      <PlusIcon />
      {FORM.begin}
    </Button>
  );
}

export function DecisionsPanel({
  project,
  session,
  isOpen,
  isAll = false,
}: {
  project: Project;
  /** Whose plan it is. Undefined for those that are in none. */
  session: Session | undefined;
  isOpen: boolean;
  /** It is one of several, in the list of everything in the project. */
  isAll?: boolean;
}) {
  const board = useBoard(project.id);
  const drafts = useDrafts();
  const box = useRef<HTMLDivElement>(null);
  const plan: Plan = session?.id ?? null;
  if (board === undefined)
    return <p className="tasks-note">{DECISIONS.looking}</p>;
  const here = planIn(board, plan);
  const waiting = here.filter(({ state }) => state === "open");
  const decided = here.filter((it) => it.state !== "open" && isThere(it));
  const aside = here.filter((it) => !isThere(it));
  const fresh = drafts.get(newIn(plan));
  const strays = [...drafts].filter(
    ([id, draft]) =>
      draft.from !== undefined &&
      draft.plan === plan &&
      // Another window can have moved it, and then its form is over there.
      !board.some((it) => it.id === id && it.state === "open"),
  );
  const isEmpty = here.length === 0 && fresh === undefined;
  const rows = (decisions: readonly Decision[]) =>
    decisions.map((decision) => (
      <Row
        key={decision.id}
        decision={decision}
        project={project}
        plan={plan}
        isOpen={isOpen}
      />
    ));
  return (
    <div
      ref={box}
      className="decisions"
      data-tour-part={isAll ? undefined : "decisions"}
    >
      {!isAll && isEmpty && (
        <Empty project={project} isOpen={isOpen && session !== undefined} />
      )}
      {!isAll &&
        strays.map(([id, draft]) => <Stray key={id} id={id} draft={draft} />)}
      {/* One list, so that one that is answered stays where the keyboard is. */}
      {waiting.length + decided.length > 0 && (
        <ul className="decision-list">{rows([...waiting, ...decided])}</ul>
      )}
      {!isAll && isOpen && session && fresh && (
        <NewForm
          project={project}
          session={session.id}
          draft={fresh}
          leave={() => {
            const part = box.current?.closest(".plan-part");
            requestAnimationFrame(() =>
              part?.querySelector<HTMLElement>("[data-add-decision]")?.focus(),
            );
          }}
        />
      )}
      {aside.length > 0 && <Aside count={aside.length}>{rows(aside)}</Aside>}
      {!isAll && <DroppedOnes project={project} plan={plan} isOpen={isOpen} />}
    </div>
  );
}

function Empty({ project, isOpen }: { project: Project; isOpen: boolean }) {
  if (!isOpen) return <p className="tasks-note">{DECISIONS.emptyClosed}</p>;
  if (project.decisions_suggest)
    return <p className="tasks-note">{DECISIONS.empty}</p>;
  return (
    <p className="tasks-note">
      {DECISIONS.emptyOff}{" "}
      <a className="plan-link" href={placeOf.projectSettings(project.id)}>
        Project settings
      </a>
    </p>
  );
}

function Aside({ count, children }: { count: number; children: ReactNode }) {
  const id = useId();
  return (
    <section className="tasks-more" aria-labelledby={id}>
      <h4 id={id}>
        {ASIDE.title} <span className="plan-count">{count}</span>
      </h4>
      <p className="tasks-note">{ASIDE.why(count)}</p>
      <ul className="decision-list">{children}</ul>
    </section>
  );
}

/** Of one plan, or of the whole project. */
export function DroppedOnes({
  project,
  plan,
  isOpen,
}: {
  project: Project;
  plan: Plan | "all";
  isOpen: boolean;
}) {
  const name = `dropped-decisions/${project.id}/${plan ?? "none"}`;
  const dropped = useDropped(project.id, plan, useOpened(name));
  // One that was just opened again is above already.
  const above = new Set(useBoard(project.id)?.map(({ id }) => id));
  if (dropped === undefined || dropped.count === 0) return null;
  const { count, decisions } = dropped;
  return (
    <Fold
      name={name}
      state="dropped"
      title={DROPPED.title}
      why={DROPPED.why}
      count={count}
    >
      {decisions === undefined ? (
        <p className="tasks-note">{DECISIONS.looking}</p>
      ) : (
        <ul className="decision-list">
          {decisions
            .filter(({ id }) => !above.has(id))
            .map((decision) => (
              <li key={decision.id}>
                <DecisionCard
                  decision={decision}
                  isOpen={isOpen}
                  place="plan"
                />
              </li>
            ))}
        </ul>
      )}
    </Fold>
  );
}

// One of them ----------------------------------------------------------------------

/** What is open at a row: its menu, or where it can go. */
interface Opened {
  is: "more" | "places";
  at: Anchor;
  number: number;
}

function Row({
  decision,
  project,
  plan,
  isOpen,
}: {
  decision: Decision;
  project: Project;
  plan: Plan;
  isOpen: boolean;
}) {
  const { id, number, state, question } = decision;
  const row = useRef<HTMLLIElement>(null);
  const { busy, problem, run } = useAction("Not changed.");
  const [notice, setNotice] = useState<string>();
  // As with a task: one can be opened again before the browser has told that it
  // was closed.
  const [menu, setMenu] = useState<Opened>();
  const opened = useRef(0);
  const open = (is: Opened["is"], at: Anchor) => {
    opened.current += 1;
    setMenu({ is, at, number: opened.current });
  };
  const close = () => setMenu(undefined);
  const places = usePlaces(project, plan);
  // Also out of the plan of a closed session, which nothing can go into.
  const isMovable = canMove(project, plan, places);
  const draft = useDrafts().get(id);
  const isWaiting = state === "open";
  const isWanted = useWanted(id);
  useEffect(() => {
    if (!isWanted) return;
    row.current?.scrollIntoView({ block: "center" });
    row.current
      ?.querySelector<HTMLElement>("[data-decision]")
      ?.focus({ preventScroll: true });
    isThereNow();
  }, [isWanted]);
  const say = (job: () => Promise<boolean>, done: () => void) => {
    const next = nextTo(row.current);
    void run(async () => {
      const isDone = await job();
      setNotice(isDone ? undefined : STALE);
      if (!isDone) return;
      done();
      next();
    });
  };
  const goTo = (to: Plan) =>
    say(
      () => moveTo(decision, to),
      () => {
        const text = MOVED.isIn(number, planName(to));
        const moved = { ...decision, plan_session_id: to };
        // There is no way back into the plan of a closed session.
        if (!isOpen) return toast({ text });
        toast({ text, undo: async () => void (await moveTo(moved, plan)) });
      },
    );
  if (draft && isWaiting && isOpen)
    return (
      <li ref={row} className="decision" data-place="plan">
        <EditForm
          decision={decision}
          draft={draft}
          leave={() => {
            const at = row.current;
            requestAnimationFrame(() => {
              // The form had it, unless the user has gone on already.
              const { activeElement: now } = document;
              if (now === null || now === document.body) buttonIn(at)?.focus();
            });
          }}
        />
      </li>
    );
  const name = (
    <>
      <span>{nameOf(number)}</span>
      <bdi>{written(question)}</bdi>
    </>
  );
  const item = (id: string, name: string, run: () => void) => ({
    id,
    name,
    run,
  });
  const groups = [
    {
      items: [
        ...(isWaiting
          ? [item("edit", WAYS.edit, () => beginEdit(decision))]
          : [
              item("reopen", WAYS.reopen, () =>
                say(
                  () => reopen(decision),
                  () => announce(DONE.reopened),
                ),
              ),
            ]),
      ],
    },
    {
      items: [
        ...(isMovable
          ? [item("move", MOVE.to, () => menu && open("places", menu.at))]
          : []),
        item("drop", WAYS.drop, () =>
          say(
            () => drop(decision),
            () => toast({ text: DONE.dropped }),
          ),
        ),
      ],
    },
  ];
  return (
    <li ref={row}>
      <DecisionCard
        decision={decision}
        isOpen={isOpen}
        place="plan"
        isFolded
        ways={
          <>
            {isOpen && !isThere(decision) && (
              <Button
                weight="quiet"
                busy={busy}
                onClick={() =>
                  say(
                    () => keep(decision),
                    () => announce(DONE.kept),
                  )
                }
              >
                {WAYS.keep}
              </Button>
            )}
            {isOpen && (
              <MenuButton
                aria-label={WAYS.more(number)}
                title={WAYS.more(number)}
                isShown={menu?.is === "more"}
                show={(at) => open("more", at)}
              >
                <MoreIcon />
              </MenuButton>
            )}
            {!isOpen && isMovable && (
              <MenuButton
                isShown={menu?.is === "places"}
                show={(at) => open("places", at)}
              >
                {MOVE.to}
              </MenuButton>
            )}
          </>
        }
      />
      {notice !== undefined && <p className="waiting-notice">{notice}</p>}
      {problem !== undefined && <Problem>{problem}</Problem>}
      {menu?.is === "more" && (
        <Menu
          key={menu.number}
          at={menu.at}
          label={WAYS.more(number)}
          title={name}
          groups={groups}
          close={close}
        />
      )}
      {menu?.is === "places" && (
        <MoveMenu
          key={menu.number}
          label={MOVED.what(number)}
          title={name}
          plan={plan}
          places={places}
          at={menu.at}
          move={goTo}
          close={close}
        />
      )}
    </li>
  );
}

const buttonIn = (row: Element | null | undefined) =>
  row?.querySelector<HTMLElement>(".decision-ways button");

/**
 * Where the keyboard goes on when this row is gone: to the one after it, or the
 * one before it. Whoever is somewhere else by then stays there.
 */
function nextTo(row: Element | null): () => void {
  const near = [row?.nextElementSibling, row?.previousElementSibling];
  return () =>
    requestAnimationFrame(() => {
      const { activeElement: now } = document;
      if (now !== null && now !== document.body) return;
      const next = near.map(buttonIn).find((it) => it?.isConnected);
      if (next) next.focus();
      else keepFocus();
    });
}
