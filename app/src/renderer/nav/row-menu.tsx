// The menu of a project and of a session in the sidebar: with the right button of
// the mouse, with the menu key, or from the button on the row. Each entry does what
// its button does elsewhere, and is called the same. What moves a folder away is
// the last one, by itself, and asks first.

import type { Project, Session } from "@goober/protocol";
import {
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  beginning,
  Name,
  plainName,
  plainSession,
  SessionName,
  written,
} from "../identifiers/names.tsx";
import { startIn, startThere } from "../session/start-in.ts";
import { toast } from "../settings/parts/messages.ts";
import { Icon } from "../shell/icons.tsx";
import { lookIfOld, lookOnce, useLooks } from "../tools/found.ts";
import { RUNNABLE, TOOL_NAMES } from "../tools/names.ts";
import {
  type Anchor,
  anchorOf,
  Menu,
  type MenuGroup,
  type MenuItem,
} from "../workarea/menu.tsx";
import { canGo, goWords, RemoveDialog } from "../workspaces/remove-dialog.tsx";
import { LONGEST_NAME } from "../workspaces/slug.ts";
import { installed } from "../workspaces/then-open.tsx";
import type { Work } from "../workspaces/when-ready.ts";
import { explain } from "./data/problems.ts";
import {
  renameSession,
  setProjectOpen,
  setSessionState,
  updateProject,
} from "./data/workspace.ts";
import { type Foldable, turn, turnAll, turnByKey } from "./fold-button.tsx";
import { goTo, placeOf } from "./places.ts";

/** The most characters in the title of a session, as in the engine. */
const LONGEST_TITLE = 200;

/** What the row itself needs to know. */
export interface RowMenu {
  /** For the element around the whole row. */
  on: {
    ref: Ref<HTMLDivElement>;
    onContextMenu: (event: MouseEvent<HTMLElement>) => void;
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => void;
    /** Whoever is on a row may open its menu next. */
    onPointerEnter: () => void;
    onFocus: () => void;
  };
  /** Shown while the pointer or the keyboard is on the row. */
  button: ReactNode;
  /** The field for its name, in the place of the link. */
  field: ReactNode | undefined;
  /** What is on top of the page. */
  over: ReactNode;
}

const tell = (job: Promise<unknown>): void =>
  void job.catch((error) => toast({ text: explain(error) }));

/** The menu key, or what stands for it on a keyboard without one. */
const isMenuKey = ({ key, shiftKey }: KeyboardEvent): boolean =>
  key === "ContextMenu" || (shiftKey && key === "F10");

interface Rename {
  start: string;
  /** What it is called without a name of its own. */
  hint?: string;
  /** So many characters, and no more can be typed. */
  most: number;
}

/** What puts the field for a name into a row, by the session that has the name. */
const naming = new Map<string, { row: () => HTMLElement | null; go(): void }>();

/** To give this session a name in its row, while that is on the screen. */
export function renameInRow(session: string): (() => void) | undefined {
  const it = naming.get(session);
  return it?.row()?.checkVisibility() ? it.go : undefined;
}

function useRow({
  name,
  title,
  groups,
  rename,
  folding,
  session,
}: {
  name: string;
  title: ReactNode;
  /** The one that is called by this name. */
  session: string | undefined;
  folding?: Foldable | undefined;
  /** Asked for each time that it opens. */
  groups: (edit: () => void) => MenuGroup[];
  rename: Rename & { save: (name: string) => void };
}): RowMenu {
  // As it was when it opened: nothing in it moves under the pointer.
  const [open, setOpen] = useState<{ at: Anchor; groups: MenuGroup[] }>();
  const [isNaming, setNaming] = useState(false);
  const row = useRef<HTMLElement>(null);
  const wasNaming = useRef(false);
  const show = (at: Anchor, around: HTMLElement | null) => {
    row.current = around;
    setOpen({ at, groups: groups(() => setNaming(true)) });
    // For the next time.
    for (const tool of RUNNABLE) lookIfOld(tool);
  };
  const whole = useRef<HTMLDivElement>(null);
  /** Where the keyboard was, if that wasn't in this row. */
  const from = useRef<HTMLElement>(undefined);
  useEffect(() => {
    if (session === undefined) return;
    const it = {
      row: () => whole.current,
      go() {
        const { activeElement } = document;
        if (activeElement instanceof HTMLElement) from.current = activeElement;
        setNaming(true);
      },
    };
    naming.set(session, it);
    return () => {
      if (naming.get(session) === it) naming.delete(session);
    };
  }, [session]);
  useEffect(() => {
    // The field had the keyboard, and it goes on at the row, or where it was.
    if (
      wasNaming.current &&
      !isNaming &&
      document.activeElement === document.body
    )
      (from.current ?? row.current?.querySelector<HTMLElement>("a"))?.focus();
    if (!isNaming) from.current = undefined;
    wasNaming.current = isNaming;
  }, [isNaming]);
  return {
    on: {
      ref: whole,
      onContextMenu: (event) => {
        // In the field it is about its text.
        if (isNaming) return;
        event.preventDefault();
        const { clientX: x, clientY: y, currentTarget } = event;
        show({ x, y, width: 0, height: 0 }, currentTarget);
      },
      onKeyDown: (event) => {
        if (isNaming) return;
        if (folding && turnByKey(folding, event.key))
          return event.preventDefault();
        if (!isMenuKey(event)) return;
        event.preventDefault();
        show(anchorOf(event.currentTarget), event.currentTarget);
      },
      onPointerEnter: lookOnce,
      onFocus: lookOnce,
    },
    button: !isNaming && (
      <button
        type="button"
        className="tree-more"
        aria-label={`Menu for ${name}`}
        title="Menu"
        aria-haspopup="menu"
        aria-expanded={open !== undefined}
        onClick={({ currentTarget }) =>
          show(anchorOf(currentTarget), currentTarget.parentElement)
        }
      >
        <Icon>
          <circle cx="3.500" cy="8" r=".8" />
          <circle cx="8" cy="8" r=".8" />
          <circle cx="12.500" cy="8" r=".8" />
        </Icon>
      </button>
    ),
    field: isNaming ? (
      <NameField
        {...rename}
        done={(name) => {
          setNaming(false);
          if (name !== undefined && name !== rename.start) rename.save(name);
        }}
      />
    ) : undefined,
    over: open && (
      <Menu
        {...open}
        label={name}
        title={title}
        close={() => setOpen(undefined)}
      />
    ),
  };
}

/** As with a tab: Enter keeps it, Escape doesn't, and going away keeps it. */
function NameField({
  start,
  hint,
  most,
  done,
}: Rename & { done: (name: string | undefined) => void }) {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    // After the menu, which gives the keyboard back to where it was.
    queueMicrotask(() => field.current?.select());
  }, []);
  return (
    <input
      ref={field}
      className="tree-field"
      aria-label="Name"
      autoComplete="off"
      spellCheck={false}
      dir="auto"
      maxLength={most}
      placeholder={hint}
      defaultValue={start}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Enter") done(event.currentTarget.value.trim());
        else if (event.key === "Escape") done(undefined);
        else return;
        event.preventDefault();
      }}
      onBlur={({ currentTarget }) => done(currentTarget.value.trim())}
    />
  );
}

// What can be started in both ----------------------------------------------------

function startsIn(project: string, session?: string): MenuItem[] {
  const tools = installed(useLooks.getState());
  const start = (work: Work) =>
    tell(
      session === undefined
        ? startIn(project, work)
        : startThere(session, project, work),
    );
  return [
    {
      id: "new-session",
      name: "New session",
      run: () => goTo(placeOf.newIn(project)),
    },
    {
      id: "terminal",
      name: "New terminal",
      run: () => start("terminal"),
    },
    ...tools.map(
      (tool): MenuItem => ({
        id: tool,
        name: `Start ${TOOL_NAMES[tool]}`,
        run: () => start(tool),
      }),
    ),
  ];
}

function foldsOf(folding: Foldable): MenuItem[] {
  const does = folding.isFolded ? "Show" : "Hide";
  return [
    { id: "fold", name: `${does} its sessions`, run: () => turn(folding) },
    {
      id: "fold-all",
      name: `${does} sessions of all projects`,
      run: () => turnAll(folding),
    },
  ];
}

/** Put away, with a way back in the message. */
const putAway = (name: string, set: (away: boolean) => Promise<unknown>) =>
  tell(
    set(true).then(() =>
      toast({ text: `${name} is closed.`, undo: () => set(false) }),
    ),
  );

// The two kinds of rows -----------------------------------------------------------

/** With `both` the row stands for its only session as well, which has its name. */
export function useProjectMenu(
  project: Project,
  both: Session | undefined,
  /** Undefined when it has no rows below it. */
  folding: Foldable | undefined,
): RowMenu {
  const { id } = project;
  const name = plainName(project.name);
  const [isAsking, setAsking] = useState(false);
  const menu = useRow({
    name,
    folding,
    session: both?.id,
    title: <Name of={project.name} />,
    rename: {
      start: written(project.name),
      most: LONGEST_NAME,
      // Without a name it keeps the one it has.
      save: (name) => {
        if (name === "") return;
        const named = updateProject({ id, name });
        tell(both ? named.then(() => renameSession(both.id, name)) : named);
      },
    },
    groups: (edit) => [
      {
        items: [
          {
            id: "open",
            name: "Open",
            run: () =>
              goTo(both ? placeOf.session(both.id) : placeOf.project(id)),
          },
          ...startsIn(id),
        ],
      },
      { items: folding ? foldsOf(folding) : [] },
      {
        items: [
          { id: "rename", name: "Rename", run: edit },
          {
            id: "close",
            name: "Close this project",
            run: () => putAway(name, (away) => setProjectOpen(id, !away)),
          },
        ],
      },
      {
        items: canGo(project)
          ? [
              {
                id: "remove",
                name: goWords(project),
                run: () => setAsking(true),
              },
            ]
          : [],
      },
    ],
  });
  return {
    ...menu,
    over: (
      <>
        {menu.over}
        {isAsking && (
          <RemoveDialog project={project} closed={() => setAsking(false)} />
        )}
      </>
    ),
  };
}

export function useSessionMenu(session: Session): RowMenu {
  const { id, project_id: project, title } = session;
  const name = plainSession(session);
  return useRow({
    name,
    session: id,
    title: <SessionName of={session} />,
    rename: {
      start: written(title),
      hint: beginning(session),
      most: LONGEST_TITLE,
      save: (title) => tell(renameSession(id, title)),
    },
    groups: (edit) => [
      {
        items: [
          { id: "open", name: "Open", run: () => goTo(placeOf.session(id)) },
          ...startsIn(project, id),
        ],
      },
      {
        items: [
          { id: "rename", name: "Rename", run: edit },
          {
            id: "close",
            name: "Close this session",
            run: () =>
              putAway(name, (away) =>
                setSessionState(id, away ? "closed" : "open"),
              ),
          },
        ],
      },
    ],
  });
}
