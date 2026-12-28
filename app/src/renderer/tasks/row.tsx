// One task in the list. Closed it is a line to read. A click opens it, and then
// all of it is there, with words on everything that can be done with it. The menu
// and the button at the end of the line are short cuts to the same.

import type { Project, Task } from "@goober/protocol";
import {
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  useId,
  useRef,
  useState,
} from "react";
import { announce, toast } from "../settings/parts/messages.ts";
import { Button } from "../settings/parts/parts.tsx";
import { call } from "../shell/engine.ts";
import { DownIcon, MoreIcon } from "../shell/icons.tsx";
import { type Anchor, anchorOf, Menu } from "../workarea/menu.tsx";
import { ComesAfter, chooserOf, waitsFor } from "./after.tsx";
import { isChanged, type Words } from "./data/drafts.ts";
import { change, type Plan } from "./data/lists.ts";
import {
  DOWN,
  END,
  move,
  moveTo,
  planName,
  TOP,
  type To,
  UP,
} from "./data/move.ts";
import { setOpened, useOpened } from "./data/opened.ts";
import { drafts, edit, useDrafts, wordsOf } from "./data/writing.ts";
import { Grip, type GripProps } from "./drag.tsx";
import { focusForm, focusIn, focusNext, rootOf, stayWith } from "./focus.ts";
import { EditForm } from "./form.tsx";
import { canMove, MoveMenu, usePlaces } from "./move-menu.tsx";
import {
  AskedBefore,
  Rest,
  Source,
  Title,
  usePlace,
  Versions,
  Warnings,
} from "./text.tsx";
import { Trouble, useDoing } from "./trouble.tsx";
import { MOVE, numberOf, TASK } from "./words.ts";

export interface RowProps {
  task: Task;
  project: Project;
  /** Whose plan this is. */
  plan: Plan;
  /** In whose tab this is. Undefined in the list of everything. */
  tab: string | undefined;
  /** Those of this plan, in their order, and those of the whole project. */
  shown: readonly Task[];
  all: readonly Task[];
  /** Otherwise it can be read. */
  isOpen: boolean;
  grip: GripProps;
  /** Where a task that is held would go. */
  drop: "before" | "after" | undefined;
  isHeld: boolean;
}

/** The number and the title, which open and close it. */
export function Head({
  task,
  body,
  isOpened,
  onKeyDown,
}: {
  task: Task;
  /** The id of what it opens. */
  body: string;
  isOpened: boolean;
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
}) {
  return (
    <button
      type="button"
      className="task-open"
      aria-expanded={isOpened}
      aria-controls={isOpened ? body : undefined}
      onClick={() => setOpened(task.id, !isOpened)}
      onKeyDown={onKeyDown}
    >
      <DownIcon />
      <span className="task-number">{numberOf(task.number)}</span>{" "}
      <Title of={task.title} />
    </button>
  );
}

/** Up and down go from one task to the next, in all lists of the page. */
export function walk(event: KeyboardEvent<HTMLElement>): void {
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const all = [
    ...(rootOf(event.currentTarget)?.querySelectorAll<HTMLElement>(
      ".task-open",
    ) ?? []),
  ];
  const at = all.indexOf(event.currentTarget);
  const to = new Map([
    ["ArrowDown", at + 1],
    ["ArrowUp", at - 1],
    ["Home", 0],
    ["End", all.length - 1],
  ]).get(event.key);
  if (to === undefined) return;
  event.preventDefault();
  all[to]?.focus();
}

/** What is open in a row: its menu, or where the task can go. */
interface Opened {
  is: "more" | "places";
  at: Anchor;
  number: number;
}

export function TaskRow({
  task,
  project,
  plan,
  tab,
  shown,
  all,
  isOpen,
  grip,
  drop,
  isHeld,
}: RowProps) {
  const { id, number, revision, state } = task;
  const body = useId();
  const row = useRef<HTMLLIElement>(null);
  // Each has a number of its own. One can be opened again before the browser has
  // told that it was closed, and has to begin anew then.
  const [menu, setMenu] = useState<Opened>();
  const opened = useRef(0);
  const open = (is: Opened["is"]) => (at: Anchor) => {
    opened.current += 1;
    setMenu({ is, at, number: opened.current });
  };
  const close = () => setMenu(undefined);
  const doing = useDoing(project);
  const others = usePlaces(project, plan);
  // Also out of the plan of a closed session, which nothing can go into.
  const isMovable = canMove(project, plan, others);
  const draft = useDrafts(project.id).get(id);
  const isWritten = draft !== undefined && isOpen;
  const isOpened = useOpened(id) || isWritten;

  const begin = (root: Element | null, words?: Words) => {
    edit(task, plan, words);
    setOpened(id, true);
    focusForm(root, id);
  };
  const go = async (to: To, root: Element | null) => {
    await move({ project: project.id, plan, id }, to, doing.run);
    stayWith(root, id);
  };
  /** It leaves this list, and the keyboard goes on with the next one. */
  const leave = async (
    root: Element | null,
    job: () => Promise<unknown>,
  ): Promise<void> => {
    const hadIt = root?.contains(document.activeElement) ?? false;
    const next = focusNext(root, id);
    if (!(await doing.run(job))) return;
    if (draft && !isChanged(draft)) drafts.forget(project.id, id);
    setOpened(id, false);
    if (hadIt) next();
  };
  const markDone = (root: Element | null) =>
    leave(root, async () => {
      const at = { task_id: id, revision };
      await change(project.id, () => call("tasks.mark_done", at));
      toast({ text: TASK.isDone(number), undo: () => reopen(task) });
    });
  const takeOff = (root: Element | null) =>
    leave(root, async () => {
      const at = { task_id: id, revision };
      await change(project.id, () => call("tasks.drop", at));
      toast({ text: TASK.isDropped(number) });
    });
  const goTo = (to: Plan, root: Element | null) =>
    leave(root, async () => {
      await moveTo(task, plan, to);
      const text = MOVE.isIn(number, planName(to));
      // There is no way back into the plan of a closed session.
      if (isOpen) toast({ text, undo: () => moveTo(task, to, plan) });
      else toast({ text });
    });

  const place = shown.findIndex((each) => each.id === id);
  const at = () => rootOf(row.current);
  const item = (
    id: string,
    name: string,
    run: () => unknown,
    aside?: string,
  ) => ({ id, name, ...(aside ? { aside } : {}), run: () => void run() });
  const name = (
    <>
      <span>{numberOf(number)}</span>
      <bdi>{wordsOf(task).title}</bdi>
    </>
  );
  const isFirst = place === 0;
  const isLast = place === shown.length - 1;
  const toPlaces = isMovable && (
    <MenuButton isShown={menu?.is === "places"} show={open("places")}>
      {MOVE.to}
    </MenuButton>
  );
  return (
    <li
      ref={row}
      className="task"
      data-task={id}
      data-state={state}
      data-drop={drop}
      data-held={isHeld || undefined}
    >
      {isOpen && shown.length > 1 && <Grip {...grip} />}
      <div className="task-line">
        <Head
          task={task}
          body={body}
          isOpened={isOpened}
          onKeyDown={(event) => {
            const step = { ArrowUp: UP, ArrowDown: DOWN }[event.key];
            if (!event.altKey || event.metaKey || step === undefined)
              return walk(event);
            event.preventDefault();
            if (isOpen) void go(step, rootOf(event.currentTarget));
          }}
        />
        {state === "asked" && <span className="task-state">{TASK.asked}</span>}
        {isOpen && (
          <div className="task-actions">
            {!isOpened && (
              <Button
                weight="quiet"
                busy={doing.busy}
                onClick={({ currentTarget }) =>
                  void markDone(rootOf(currentTarget))
                }
              >
                {TASK.markDone}
              </Button>
            )}
            <MenuButton
              aria-label={TASK.more(number)}
              title={TASK.more(number)}
              isShown={menu?.is === "more"}
              show={open("more")}
            >
              <MoreIcon />
            </MenuButton>
          </div>
        )}
        {!isOpen && !isOpened && toPlaces && (
          <div className="task-actions">{toPlaces}</div>
        )}
      </div>
      <Notes task={task} all={all} isOpened={isOpened} />
      <Trouble of={doing.failed} project={project} session={tab} />
      {isOpened && (
        <div className="task-body" id={body}>
          {isWritten ? (
            <EditForm
              task={task}
              project={project}
              session={tab}
              draft={draft}
            />
          ) : (
            <>
              <Rest of={task} />
              <Warnings of={task} />
              <ComesAfter
                task={task}
                shown={shown}
                all={all}
                project={project}
                isOpen={isOpen}
              />
              <Source of={task} />
              <AskedBefore of={task} />
              <Before
                task={task}
                write={isOpen ? (words) => begin(at(), words) : undefined}
              />
              {isOpen && (
                <div className="buttons">
                  <Button
                    busy={doing.busy}
                    onClick={({ currentTarget }) =>
                      void markDone(rootOf(currentTarget))
                    }
                  >
                    {TASK.markDone}
                  </Button>
                  <Button
                    weight="quiet"
                    onClick={({ currentTarget }) =>
                      begin(rootOf(currentTarget))
                    }
                  >
                    {TASK.edit}
                  </Button>
                  {toPlaces}
                  <Button
                    weight="quiet"
                    busy={doing.busy}
                    onClick={({ currentTarget }) =>
                      void takeOff(rootOf(currentTarget))
                    }
                  >
                    {TASK.drop}
                  </Button>
                </div>
              )}
              {!isOpen && toPlaces && <div className="buttons">{toPlaces}</div>}
            </>
          )}
        </div>
      )}
      {menu?.is === "more" && (
        <Menu
          key={menu.number}
          at={menu.at}
          label={TASK.more(number)}
          title={name}
          groups={[
            {
              items: [
                item("done", TASK.markDone, () => markDone(at())),
                item("edit", TASK.edit, () => begin(at())),
              ],
            },
            {
              items: [
                ...(isFirst
                  ? []
                  : [
                      item("up", TASK.up, () => go(UP, at()), "⌥↑"),
                      item("top", TASK.toTop, () => go(TOP, at())),
                    ]),
                ...(isLast
                  ? []
                  : [
                      item("down", TASK.down, () => go(DOWN, at()), "⌥↓"),
                      item("end", TASK.toEnd, () => go(END, at())),
                    ]),
                ...(isFirst
                  ? []
                  : [
                      item("after", TASK.comesAfter, () => {
                        setOpened(id, true);
                        setOpened(chooserOf(id), true);
                        focusIn(row.current, ".task-after input");
                      }),
                    ]),
              ],
            },
            {
              items: [
                ...(isMovable
                  ? [item("move", MOVE.to, () => open("places")(menu.at))]
                  : []),
                item("drop", TASK.drop, () => takeOff(at())),
              ],
            },
          ]}
          close={close}
        />
      )}
      {menu?.is === "places" && (
        <MoveMenu
          key={menu.number}
          label={MOVE.what(number)}
          title={name}
          plan={plan}
          places={others}
          at={menu.at}
          move={(to) => void goTo(to, at())}
          close={close}
        />
      )}
    </li>
  );
}

/**
 * The browser closes a menu at any click outside of it, so also at one on what
 * opened it. That click opens nothing.
 */
export function MenuButton({
  isShown,
  show,
  ...rest
}: {
  isShown: boolean;
  show: (at: Anchor) => void;
} & Pick<ComponentProps<typeof Button>, "aria-label" | "title" | "children">) {
  const closes = useRef(false);
  return (
    <Button
      {...rest}
      weight="quiet"
      aria-haspopup="menu"
      aria-expanded={isShown}
      onPointerDown={() => {
        closes.current = isShown;
      }}
      onClick={({ currentTarget }) => {
        if (!closes.current) show(anchorOf(currentTarget));
        closes.current = false;
      }}
    />
  );
}

/** The way back from a mark: it says the same, and is to be done again. */
export async function reopen(task: Task): Promise<void> {
  const { id, project_id, number, revision } = task;
  const { title, details, doneWhen: done_when } = wordsOf(task);
  await change(project_id, () =>
    call("tasks.edit", { task_id: id, revision, title, details, done_when }),
  );
  announce(TASK.isOpenAgain(number));
}

/** What somebody who reads down the list has to know of it, if there is any. */
function Notes({
  task,
  all,
  isOpened,
}: {
  task: Task;
  all: readonly Task[];
  isOpened: boolean;
}) {
  const { session_id, thread_id, plan_session_id } = task;
  const waits = waitsFor(task, all);
  const notes: ReactNode[] = [];
  if (waits.length > 0) notes.push(TASK.after(waits));
  if (
    session_id !== null &&
    (thread_id !== null || session_id !== plan_session_id)
  )
    notes.push(<CameFrom session={session_id} thread={thread_id} />);
  if (wordsOf(task).doneWhen === "") notes.push(TASK.noDoneWhen);
  if (notes.length === 0 || isOpened) return null;
  return (
    <p className="task-notes">
      {notes.map((note, at) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: they stay in their order.
        <span key={at}>{note}</span>
      ))}
    </p>
  );
}

const CameFrom = ({
  session,
  thread,
}: {
  session: string;
  thread: string | null;
}): string => TASK.from(usePlace(session, thread));

function Before({
  task,
  write,
}: {
  task: Task;
  write: ((words: Words) => void) | undefined;
}) {
  const name = `before/${task.id}`;
  const isOpened = useOpened(name);
  if (task.revision === 1) return null;
  return (
    <>
      <p className="task-soft">
        <button
          type="button"
          className="plan-link"
          aria-expanded={isOpened}
          onClick={() => setOpened(name, !isOpened)}
        >
          {TASK.before}
        </button>
      </p>
      {isOpened && <Versions task={task} edit={write} />}
    </>
  );
}
