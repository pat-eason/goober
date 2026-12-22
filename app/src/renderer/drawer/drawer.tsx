// The drawer beside the tabs of a session: what is in the folder of the project
// and what has changed there. It only looks, and changes nothing.
//
// - Whether it is open, on which part and how wide is kept with the tabs of the
//   session. It opens because the user clicked or pressed its key, and never by
//   itself.
// - The work area beside it stays as wide as two panes need. Where there is no
//   room for that the drawer lies over it, and nothing below it moves. Then it is
//   open for as long as the user looks at it, and that is not kept.
// - While its width changes, the programs in the terminals wait for the end.

import {
  type Drawer,
  LAYOUT_LIMITS,
  type DrawerPart as PartId,
  type Project,
  type ProjectFolder,
  type Session,
} from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Icon } from "../shell/icons.tsx";
import { Slot } from "../shell/slots.tsx";
import type { Area } from "../workarea/data/area.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { shortcutOf, signsOf } from "../workarea/keys.ts";
import { frontOf, stackOf } from "../workarea/layout/tree.ts";
import { LEAST_WIDTH, useRoom } from "../workarea/room.ts";
import { shownOf, useFolders } from "./data/folders.ts";
import { Edge } from "./edge.tsx";
import { Header } from "./header.tsx";
import { allParts, type Part, partOf } from "./parts.ts";
import { DRAWER } from "./words.ts";
import "./drawer.css";

const [LEAST, MOST] = LAYOUT_LIMITS.drawer;
/** As the engine has it at first. */
const USUAL = 340;
/** What is still seen of the work area when the drawer lies over it. */
const SEEN = 48;
/**
 * How long the terminals wait after the last change of the width. By then the
 * page has given them the room that they keep.
 */
const SETTLES_MS = 120;

const DrawerIcon = () => (
  <Icon>
    <rect x="2" y="3" width="12" height="10" rx="1.500" />
    <path d="M10 3v10" />
  </Icon>
);

const CloseIcon = () => (
  <Icon>
    <path d="M4.500 4.500l7 7M11.500 4.500l-7 7" />
  </Icon>
);

const tell = (job: Promise<unknown>): void => {
  job.catch((error) => toast({ text: explain(error) }));
};

/** Take the keyboard to the tab that the user was in. */
function backToWork(area: Area): void {
  const { layout, inUse } = area.state();
  const front = frontOf(layout && stackOf(layout, inUse));
  if (front) area.turnTo(front);
}

/** Give it the `key` of its session, so that another one starts anew. */
export function WithDrawer({
  session,
  project,
  children,
}: {
  session: Session;
  project: Project;
  /** What it is beside, and whether that waits for the end of a change. */
  children: (held: boolean) => ReactNode;
}) {
  const { id } = session;
  const area = areaOf(useMemo(() => ({ session: id }), [id]));
  const { drawer } = useSyncExternalStore(area.watch, area.state, area.state);
  const folders = useFolders(project.id);
  const folder = drawer && folders ? shownOf(folders, drawer) : undefined;
  const row = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const uid = useId();

  const room = useRoom(row);
  const beside = (room?.width ?? Number.POSITIVE_INFINITY) - LEAST_WIDTH;
  const isOver = beside < LEAST;
  const [isOpenOver, setOpenOver] = useState(false);
  const isOpen =
    folder !== undefined && (isOver ? isOpenOver : drawer?.open === true);
  // Somebody made room for it, and it has to be there.
  useEffect(() => {
    if (isOver || !isOpenOver) return;
    setOpenOver(false);
    tell(area.changeDrawer({ open: true }));
  }, [area, isOver, isOpenOver]);

  const most = Math.min(
    MOST,
    isOver ? Math.max(LEAST, (room?.width ?? MOST) - SEEN) : beside,
  );
  const within = (width: number) =>
    Math.round(Math.max(LEAST, Math.min(most, width)));
  const sizes = useSizes(area, drawer?.width ?? USUAL, within);

  // Counts how often the user has opened it. The keyboard goes there then.
  const [opened, setOpened] = useState(0);
  useEffect(() => {
    const it = panel.current;
    if (opened > 0)
      (
        it?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]') ??
        it
      )?.focus();
  }, [opened]);
  const show = () => {
    if (folder === undefined) return;
    if (isOver) setOpenOver(true);
    else tell(area.changeDrawer({ open: true }));
    setOpened((times) => times + 1);
  };
  const hide = () => {
    const { activeElement } = document;
    const isInside = panel.current?.contains(activeElement) === true;
    if (isOver) setOpenOver(false);
    else tell(area.changeDrawer({ open: false }));
    // What has the keyboard is gone in a moment.
    if (isInside) backToWork(area);
  };
  const toggle = () => (isOpen ? hide() : show());
  useKeys({ drawer: toggle }, false);

  /** Whoever goes on beside one that lies over it wants to see it all. */
  const leave = ({ target }: { target: EventTarget }) => {
    if (isOver && isOpen && !panel.current?.contains(target as Node))
      setOpenOver(false);
  };

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: it only hears where the user goes on.
    <div
      className="beside"
      ref={row}
      onPointerDown={leave}
      onFocus={leave}
      data-sizing={sizes.now !== undefined || undefined}
    >
      {children(sizes.now !== undefined)}
      {folder !== undefined && (
        <Slot name="drawer">
          <button
            type="button"
            className="drawer-button"
            aria-label={DRAWER.name}
            aria-expanded={isOpen}
            aria-controls={isOpen ? `${uid}drawer` : undefined}
            aria-keyshortcuts={shortcutOf("drawer")}
            title={`${DRAWER.name} ${signsOf("drawer")}`}
            onClick={toggle}
          >
            <DrawerIcon />
          </button>
        </Slot>
      )}
      {isOpen && drawer && (
        <section
          ref={panel}
          id={`${uid}drawer`}
          className="drawer"
          aria-label={DRAWER.name}
          tabIndex={-1}
          data-over={isOver || undefined}
          style={{ width: within(sizes.now ?? drawer.width) }}
          onKeyDown={(event) => {
            if (event.key !== "Escape" || !isOver || event.defaultPrevented)
              return;
            event.preventDefault();
            hide();
          }}
        >
          <Edge
            width={within(sizes.now ?? drawer.width)}
            least={LEAST}
            most={most}
            {...sizes}
          />
          <Inside
            {...{ area, drawer, folder, project, uid, hide }}
            session={id}
          />
        </section>
      )}
    </div>
  );
}

/** The width while the user changes it, and for a moment longer. */
function useSizes(
  area: Area,
  stored: number,
  within: (width: number) => number,
) {
  const [now, setNow] = useState<number>();
  // The last step can come before the page is drawn with the one before it.
  const last = useRef<number>(undefined);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const move = (width: number) => {
    clearTimeout(timer.current);
    last.current = within(width);
    setNow(last.current);
  };
  const settle = () => {
    last.current = undefined;
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setNow(undefined), SETTLES_MS);
  };
  const keep = () => {
    if (last.current === undefined) return;
    tell(area.changeDrawer({ width: last.current }));
    settle();
  };
  return {
    now,
    move,
    keep,
    cancel() {
      if (last.current === undefined) return;
      setNow(within(stored));
      settle();
    },
    reset() {
      move(USUAL);
      keep();
    },
  };
}

function Inside({
  area,
  drawer,
  folder,
  project,
  session,
  uid,
  hide,
}: {
  area: Area;
  drawer: Drawer;
  folder: ProjectFolder;
  project: Project;
  session: string;
  uid: string;
  hide: () => void;
}) {
  const part = partOf(drawer.part);
  const tabOf = (id: PartId) => `${uid}${id}`;
  const go = (to: Part) => tell(area.changeDrawer({ part: to.id }));

  const onKeyDown = (event: KeyboardEvent, at: number) => {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
      return;
    const all = allParts();
    const ways: Record<string, Part | undefined> = {
      ArrowLeft: all.at(at - 1),
      ArrowRight: all[at + 1] ?? all[0],
      Home: all[0],
      End: all.at(-1),
    };
    const to = ways[event.key];
    if (to === undefined) return;
    event.preventDefault();
    go(to);
    document.getElementById(tabOf(to.id))?.focus();
  };

  return (
    <>
      <div className="drawer-head">
        {part !== undefined && (
          <div className="drawer-tabs" role="tablist" aria-label={DRAWER.name}>
            {allParts().map((each, at) => {
              const { id, label, Icon, Mark } = each;
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  id={tabOf(id)}
                  className="drawer-tab"
                  aria-selected={id === part.id}
                  aria-controls={id === part.id ? `${uid}part` : undefined}
                  tabIndex={id === part.id ? 0 : -1}
                  onClick={() => go(each)}
                  onKeyDown={(event) => onKeyDown(event, at)}
                >
                  <Icon />
                  {label}
                  {Mark && <Mark folder={folder} />}
                </button>
              );
            })}
          </div>
        )}
        <button
          type="button"
          className="drawer-close"
          aria-label={DRAWER.close}
          title={`${DRAWER.close} ${signsOf("drawer")}`}
          onClick={hide}
        >
          <CloseIcon />
        </button>
      </div>
      <Header project={project} folder={folder} session={session} />
      {part !== undefined && (
        <div
          className="drawer-part"
          role="tabpanel"
          id={`${uid}part`}
          aria-labelledby={tabOf(part.id)}
        >
          <part.Panel
            key={`${part.id} ${folder.id}`}
            {...{ area, drawer, folder, session }}
          />
        </div>
      )}
    </>
  );
}
