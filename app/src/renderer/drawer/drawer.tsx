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
  type Session,
} from "@goober/protocol";
import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { explain } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Edge } from "../shell/edge.tsx";
import { Icon } from "../shell/icons.tsx";
import { Slot } from "../shell/slots.tsx";
import type { Area } from "../workarea/data/area.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { useKeys } from "../workarea/keyboard.ts";
import { shortcutOf, signsOf } from "../workarea/keys.ts";
import { frontOf, stackOf } from "../workarea/layout/tree.ts";
import { LEAST_WIDTH, useRoom } from "../workarea/room.ts";
import { isFindWanted, onFind, pickedText, wantFind } from "./data/find.ts";
import { shownOf, useFolders } from "./data/folders.ts";
import { FIRST_VIEW, isUnused } from "./data/view.ts";
import { useFit } from "./fit.ts";
import { Header } from "./header.tsx";
import {
  allParts,
  markOf,
  type Part,
  type PartProps,
  partOf,
} from "./parts.ts";
import { PullRequestButton } from "./pull-request/button.tsx";
import { FolderState } from "./state.tsx";
import { drawerIsReady, takeWanted } from "./wanted.ts";
import { DRAWER } from "./words.ts";
import "./all.ts";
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

const besideIn = (width: number): number => width - LEAST_WIDTH;
/** By what it measures right now. What was drawn can be from before. */
const isNarrow = (row: HTMLElement | null): boolean =>
  row !== null && besideIn(row.clientWidth) < LEAST;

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
  const { drawer: stored } = useSyncExternalStore(
    area.watch,
    area.state,
    area.state,
  );
  // Goober chose what it opened on, and so far the user has left it at that.
  // `view` has what of it isn't stored.
  const [guess, setGuess] = useState<{ view: Partial<Drawer> }>();
  const drawer = stored && { ...stored, ...guess?.view };
  const folders = useFolders(project.id);
  const folder = drawer && folders ? shownOf(folders, drawer) : undefined;
  const row = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLElement>(null);
  const uid = useId();

  const room = useRoom(row);
  const beside = besideIn(room?.width ?? Number.POSITIVE_INFINITY);
  const isOver = beside < LEAST;
  const [isOpenOver, setOpenOver] = useState(false);
  const isOpen =
    folder !== undefined && (isOver ? isOpenOver : drawer?.open === true);
  // Somebody made room for it, and it has to be there.
  useEffect(() => {
    if (isOver || !isOpenOver || isNarrow(row.current)) return;
    setOpenOver(false);
    setGuess(undefined);
    tell(area.changeDrawer({ open: true, ...guess?.view }));
  }, [area, isOver, isOpenOver, guess]);

  const most = Math.min(
    MOST,
    isOver ? Math.max(LEAST, (room?.width ?? MOST) - SEEN) : beside,
  );
  const within = (width: number) =>
    Math.round(Math.max(LEAST, Math.min(most, width)));
  const sizes = useSizes(area, drawer?.width ?? USUAL, within);

  // The user has opened it, so the keyboard goes there as soon as it is drawn. It
  // doesn't when another window has.
  const takesKeys = useRef(false);
  useEffect(() => {
    const it = panel.current;
    if (!isOpen || !it || !takesKeys.current) return;
    takesKeys.current = false;
    const tab = it.querySelector<HTMLElement>(
      '[role="tab"][aria-selected="true"]',
    );
    (tab ?? it).focus();
  }, [isOpen]);
  const show = () => {
    if (folder === undefined || !stored) return;
    const first = isUnused(stored) ? FIRST_VIEW : undefined;
    const liesOver = isNarrow(row.current);
    if (first) setGuess({ view: liesOver ? first : {} });
    takesKeys.current = true;
    if (liesOver) setOpenOver(true);
    else tell(area.changeDrawer({ open: true, ...first }));
  };
  const choose = (change: Partial<Drawer>) => {
    setGuess(undefined);
    tell(area.changeDrawer({ ...guess?.view, ...change }));
  };
  /**
   * The user wants to see this part, whatever was there before. `fromOutside` they
   * have read what has changed since the start, and all of that can be committed.
   */
  const showPart = (part: PartId, fromOutside = false) => {
    const liesOver = isNarrow(row.current);
    const isFirst = stored ? isUnused(stored) : false;
    takesKeys.current = !isOpen;
    if (liesOver) setOpenOver(true);
    choose({
      part,
      ...(!liesOver && { open: true }),
      ...((isFirst || (fromOutside && part === "changes")) && {
        compare: FIRST_VIEW.compare,
      }),
    });
  };
  const showWithKeys = (part: PartId, fromOutside = false) => {
    showPart(part, fromOutside);
    // It was open here already, and the user has just come to it.
    if (isOpen) document.getElementById(`${uid}${part}`)?.focus();
  };
  const showWanted = useEffectEvent(() => {
    const part = takeWanted(id);
    if (part !== undefined) showWithKeys(part, true);
  });
  useEffect(() => showWanted(), []);
  const instead = (part: PartId) => {
    if (isOver) setGuess({ view: { ...guess?.view, part } });
    else choose({ part });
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
  const ready = folder?.state === "ready" ? folder.id : undefined;
  const find = () => {
    const picked = pickedText(document.getSelection()?.toString());
    if (ready !== undefined) wantFind(ready, picked);
  };
  const showFind = useEffectEvent(() => {
    if (ready === undefined || !isFindWanted(ready)) return;
    showPart("files");
    // The field takes it, and not the name of the part.
    takesKeys.current = false;
  });
  useEffect(() => {
    if (ready !== undefined) showFind();
    return onFind(() => showFind());
  }, [ready]);
  const showBeside = useEffectEvent((part: PartId) => showWithKeys(part));
  useEffect(
    () =>
      ready === undefined
        ? undefined
        : drawerIsReady(id, (part) => showBeside(part)),
    [id, ready],
  );
  useKeys({ drawer: toggle, find_in_files: find }, false);
  const isOnPullRequest = isOpen && drawer?.part === "pull_request";

  /**
   * Whoever goes on beside one that lies over it wants to see it all. React tells of
   * the buttons in the top bar as well, and those open and close it themselves.
   */
  const leave = ({ target }: { target: EventTarget }) => {
    const isAt = (it: HTMLElement | null) => it?.contains(target as Node);
    if (isOver && isOpen && isAt(row.current) && !isAt(panel.current))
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
          {folder.state === "ready" && (
            <PullRequestButton
              folder={folder}
              isShown={isOnPullRequest}
              drawer={isOpen ? `${uid}drawer` : undefined}
              press={() =>
                isOnPullRequest ? hide() : showPart("pull_request")
              }
            />
          )}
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
            label={DRAWER.width}
            side="right"
            width={within(sizes.now ?? drawer.width)}
            least={LEAST}
            most={most}
            {...sizes}
          />
          <Inside
            {...{ area, drawer, folder, project, uid, hide, choose }}
            instead={guess && instead}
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
  project,
  uid,
  hide,
  ...props
}: Omit<PartProps, "project"> & {
  project: Project;
  uid: string;
  hide: () => void;
}) {
  const { drawer, folder, choose, session } = props;
  // Without the folder there is nothing that they could show.
  const part = folder.state === "ready" ? partOf(drawer.part) : undefined;
  const tabOf = (id: PartId) => `${uid}${id}`;
  const inside = useRef<HTMLDivElement>(null);
  const go = (to: Part) => {
    if (to !== part) choose({ part: to.id });
  };

  // The keyboard goes along when another part is shown in place of the one that
  // it is on.
  const tabs = useRef<HTMLDivElement>(null);
  useFit(tabs, part !== undefined);
  const shown = part && tabOf(part.id);
  useEffect(() => {
    if (shown !== undefined && tabs.current?.contains(document.activeElement))
      document.getElementById(shown)?.focus();
  }, [shown]);

  const onKeyDown = (event: KeyboardEvent, at: number) => {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
      return;
    // On to what it shows, as in a row of tabs of the work area.
    if (event.key === "ArrowDown") {
      const find = (what: string) =>
        inside.current?.querySelector<HTMLElement>(what);
      const first = find(".rows-list") ?? find("a, button");
      if (!first) return;
      event.preventDefault();
      first.focus();
      return;
    }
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
  };

  return (
    <>
      <div className="drawer-head">
        {part !== undefined && (
          <div
            ref={tabs}
            className="drawer-tabs"
            role="tablist"
            aria-label={DRAWER.name}
          >
            {allParts().map((each, at) => {
              const { id, label, Icon } = each;
              const Mark = markOf(each, part);
              return (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  id={tabOf(id)}
                  className="drawer-tab"
                  title={label}
                  aria-selected={id === part.id}
                  aria-controls={id === part.id ? `${uid}part` : undefined}
                  tabIndex={id === part.id ? 0 : -1}
                  onClick={() => go(each)}
                  onKeyDown={(event) => onKeyDown(event, at)}
                >
                  <Icon />
                  <span className="drawer-tab-name">{label}</span>
                  {Mark && <Mark folder={folder} drawer={drawer} />}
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
      {part === undefined ? (
        <FolderState project={project} folder={folder} />
      ) : (
        <div
          ref={inside}
          className="drawer-part"
          role="tabpanel"
          id={`${uid}part`}
          aria-labelledby={tabOf(part.id)}
        >
          <part.Panel
            key={`${part.id} ${folder.id}`}
            {...props}
            project={project.id}
          />
        </div>
      )}
    </>
  );
}
