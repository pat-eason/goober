// The work area: panes beside each other, each with a row of tabs and what is in
// the one in front. It treats all kinds of tabs alike: see kinds/kinds.ts.
//
// What is in a tab is drawn once, in a layer of its own, and stays there for as
// long as the tab is open. A move only changes where it is on the page. So a
// terminal is never taken off the page and connected again, wherever its tab goes.

import type {
  CodingRun,
  LayoutNode,
  LayoutStack,
  LayoutTab,
  Place,
  ProgramElsewhere,
} from "@goober/protocol";
import {
  type ReactNode,
  type RefObject,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { explain, explainCode, hasCode } from "../nav/data/problems.ts";
import { useSetting } from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
import { SlotGate } from "../shell/slots.tsx";
import type { Runnable } from "../tools/names.ts";
import { useUsualTool } from "../tools/usual.ts";
import { startWork } from "../workspaces/when-ready.ts";
import type { Area } from "./data/area.ts";
import { useArea, useOnDisplay } from "./data/areas.ts";
import { newIds } from "./data/ids.ts";
import { useMarks } from "./data/marks.ts";
import { DividerLine } from "./divider.tsx";
import { DragLayer, type Held, useGrab } from "./drag/drag.tsx";
import { canUndo, type Made, makeMove, undoMove } from "./drag/moves.ts";
import type { PreviewProps } from "./drag/preview.tsx";
import { tellOf, useUndoKey } from "./drag/undo.ts";
import { isolated, landedWords, movedWords } from "./drag/words.ts";
import { useHeldCommand, useKeptFocus, useKeys } from "./keyboard.ts";
import { type AreaAction, keyOfTab } from "./keys.ts";
import {
  type Doubt,
  factsOf,
  fullName,
  kindOf,
  useFacts,
} from "./kinds/kinds.ts";
import { goOnWith, tellWhyNot } from "./kinds/start-run.ts";
import { keepFile } from "./layout/open.ts";
import {
  type Divider,
  equalise,
  paneTowards,
  placePanes,
  type Rect,
  type Side,
  withRatio,
} from "./layout/panes.ts";
import {
  closePane,
  type Move,
  type Moved,
  stepInRow,
} from "./layout/plan-drop.ts";
import { shownPanes } from "./layout/shown.ts";
import {
  frontOf,
  splitOf,
  stackOf,
  stacksOf,
  stackWith,
  tabFor,
  tabsOf,
  thingOf,
  withoutTab,
} from "./layout/tree.ts";
import { type Anchor, anchorOf } from "./menu.tsx";
import { NewMenu, sessionOf, TabList, TabMenu } from "./menus.tsx";
import { MoveTo } from "./move-to.tsx";
import type { OpenWhere } from "./open-tab.ts";
import { Panel, PanelFrame, turnOf, usePanels, useTurns } from "./panels.tsx";
import { openPlan } from "./plan/open.ts";
import { useIsNarrow, useRoom, useRoomIn } from "./room.ts";
import { canClose, type DrawnTab, focusTab, TabRow } from "./tab-row.tsx";
import { Tip, useTips } from "./tooltip.tsx";
import { endedWords, saidBy, sentenceOn, spokenName } from "./words.ts";
import "./workarea.css";

/** Give it the `key` of its place, so that another place starts anew. */
export function WorkArea({
  place,
  project,
  label,
  empty,
  isBesideSized = false,
  children,
}: {
  place: Place;
  /** Whose terminals start here. Undefined for those of the home folder. */
  project: string | undefined;
  /** For a screen reader. */
  label: string;
  /** Shown while no tab is open. */
  empty?: ReactNode;
  /** What is beside it is being sized, and its programs wait for the end. */
  isBesideSized?: boolean;
  /** Once the tabs are on the page, and after them in it. */
  children?: ReactNode;
}) {
  const { area, state } = useArea(place);
  const section = useRef<HTMLElement>(null);
  const room = useRoom(section);
  const isNarrow = useIsNarrow(room);
  useLayoutEffect(() => area.setNarrow(isNarrow), [area, isNarrow]);
  useOnDisplay(area, useRoomIn(section, isNarrow));
  const isStill = useSetting("look.waiting_still") ?? false;
  const { layout, problem } = state;
  return (
    <section
      ref={section}
      className="work-area"
      aria-label={label}
      data-still={isStill || undefined}
      data-narrow={isNarrow || undefined}
    >
      {layout === undefined && (
        <p className="empty work-looking">
          {problem === undefined || problem === "not_connected"
            ? "Looking for what is open here."
            : explainCode(problem)}
        </p>
      )}
      {layout !== undefined && room !== undefined && (
        <>
          <Panes
            {...{ area, layout, project, empty, isNarrow, room, section }}
            isBesideSized={isBesideSized}
          />
          {children}
        </>
      )}
    </section>
  );
}

type Overlay =
  | { is: "new"; at: Anchor }
  | { is: "tab"; at: Anchor; tab: string }
  | { is: "list"; at: Anchor; start: string | undefined }
  | { is: "move"; at: Anchor; what: Moved };

/** Where the keyboard is, as seen from a tab. */
type Keyboard = "panel" | "row" | undefined;

function Panes({
  area,
  layout: stored,
  project,
  empty,
  isNarrow,
  isBesideSized,
  room,
  section,
}: {
  area: Area;
  layout: LayoutNode;
  project: string | undefined;
  empty: ReactNode;
  isNarrow: boolean;
  isBesideSized: boolean;
  room: Rect;
  section: RefObject<HTMLElement | null>;
}) {
  const { place } = area;
  const { inUse, used, filled, turned } = area.state();
  const uid = useId();
  const facts = useFacts();
  const marks = useMarks(place, project);
  const tips = useTips();
  const tipId = `${uid}tip`;
  const [sizing, setSizing] = useState<{ id: string; ratio: number }>();
  const sized = useRef(sizing);
  // Each has a number of its own. The same menu can be opened again before the
  // browser has told that it was closed, and has to begin anew then.
  const [overlay, setOverlay] = useState<Overlay & { number: number }>();
  const opened = useRef(0);
  const open = (next: Overlay) => {
    opened.current += 1;
    setOverlay({ ...next, number: opened.current });
  };
  const [renaming, setRenaming] = useState<{ tab: string; from: Keyboard }>();
  const [closing, setClosing] = useState<{
    tab: LayoutTab;
    from: Keyboard;
    why: Doubt;
  }>();

  // What is on display ----------------------------------------------------------

  const layout = sizing ? withRatio(stored, sizing.id, sizing.ratio) : stored;
  const shown = shownPanes(layout, { inUse, filled, isNarrow }, room);
  const stacks = stacksOf(layout);
  const front = frontOf(stackOf(layout, inUse));
  const draw = (tab: LayoutTab): DrawnTab => {
    const about = facts(tab.kind, tab.ref);
    // Nobody can tell whether a program in a plain terminal waits.
    const mark = tab.kind === "terminal" ? undefined : marks.get(thingOf(tab));
    // Others see that in how its name is written.
    const preview = tab.flags?.preview ? ", preview" : "";
    const spoken = spokenName(tab.kind, about, mark) + preview;
    return { tab, facts: about, mark, spoken };
  };
  const waits = (tab: LayoutTab) => {
    const { mark } = draw(tab);
    return mark !== undefined && "waiting" in mark;
  };
  const nameOf = (tab: LayoutTab) => fullName(facts(tab.kind, tab.ref));
  const idOf = (tab: Pick<LayoutTab, "id">, part?: "panel") =>
    uid + tab.id + (part ? "-panel" : "");

  // What the user does ----------------------------------------------------------

  const tell = (job: Promise<unknown>): Promise<unknown> =>
    job.catch((error) => toast({ text: explain(error) }));

  const keyboardAt = (tab: LayoutTab): Keyboard => {
    const { activeElement } = document;
    if (document.getElementById(idOf(tab, "panel"))?.contains(activeElement))
      return "panel";
    const inRow = activeElement?.closest(".tab-bar");
    return inRow && section.current?.contains(inRow) ? "row" : undefined;
  };
  /**
   * For what takes the engine a moment. Answers with where the keyboard is by
   * then, or with nowhere if the user has gone away from the tab meanwhile.
   */
  const followKeyboard = (tab: LayoutTab): (() => Keyboard) => {
    const from = keyboardAt(tab);
    const { activeElement: before } = document;
    return () => {
      const { activeElement: now } = document;
      // It is on the page itself once what had it is gone.
      if (now === before || now === document.body) return from;
      const parts = [idOf(tab), idOf(tab, "panel")];
      const isHere = parts.some((id) =>
        document.getElementById(id)?.contains(now),
      );
      return isHere ? keyboardAt(tab) : undefined;
    };
  };
  /** Give the keyboard back to where the user had it. */
  const settle = (from: Keyboard) => {
    const now = area.state();
    const next = frontOf(now.layout && stackOf(now.layout, now.inUse));
    if (from === undefined) return;
    if (next === undefined) document.querySelector("main")?.focus();
    else if (from === "panel") area.turnTo(next);
    else focusTab(idOf(next));
  };

  const show = (tab: Pick<LayoutTab, "id">, keyboard: boolean) =>
    void tell(area.goTo(tab.id, keyboard));

  // One after the other, so that several quick key presses open several.
  const starting = useRef(Promise.resolve<unknown>(undefined));
  const start = (where: OpenWhere) => {
    const next = () => startWork(area, project, "terminal", where);
    starting.current = starting.current.then(next);
  };

  const usualTool = useUsualTool(project);
  const startTool = (tool: Runnable) => void startWork(area, project, tool);
  const goOn = (run: CodingRun) =>
    void goOnWith(area, run.id).catch((error) => tellWhyNot(run.tool, error));

  const remove = (tab: LayoutTab) =>
    area.change((now) => withoutTab(now, tab.id), { again: true });
  // The engine takes a moment to find out. Who presses the key twice in it means
  // one tab, and is asked once.
  const leaving = useRef(new Set<string>());
  const close = (tab: LayoutTab) => {
    // As it is now, and not when this was drawn.
    const { closes } = factsOf(tab.kind, tab.ref);
    const kind = kindOf(tab.kind);
    const keyboard = followKeyboard(tab);
    const { ref } = tab;
    if (closes === "never" || closes === "not_now") {
      const text = kind?.stays ?? "Goober is still finding out what runs here.";
      toast({ text });
      return;
    }
    if (leaving.current.has(tab.id)) return;
    leaving.current.add(tab.id);
    const end = async () => {
      if (ref !== null && closes === "asks") {
        const find = kind?.closeIfIdle;
        const why = find ? await find(ref) : "unknown";
        if (why !== undefined) {
          setClosing({ tab, from: keyboard(), why });
          return;
        }
      } else if (ref !== null) await kind?.close?.(ref);
      const from = keyboard();
      const stored = remove(tab);
      // Not once that is stored, because the user goes on meanwhile.
      settle(from);
      await stored;
    };
    void tell(end().finally(() => leaving.current.delete(tab.id)));
  };

  const undo = (made: Made): Promise<void> => {
    const before = area.state();
    const front =
      before.layout && frontOf(stackOf(before.layout, before.inUse));
    // The button in the message goes away, and the keyboard has to go somewhere.
    const from = document.activeElement?.closest(".toast")
      ? "panel"
      : front && keyboardAt(front);
    const undone = undoMove(area, made);
    // Another session can be on display by now.
    const isSeen = section.current !== null;
    if (isSeen && area.state().layout !== before.layout) settle(from);
    return undone;
  };
  useUndoKey(
    area,
    (made) => void tell(undo(made).then(() => announce("Undone."))),
  );

  /** `said` is for whoever sees at once what became of it. */
  const move = (
    it: Move,
    { said, wasFilled }: { said?: string; wasFilled?: boolean } = {},
  ) => {
    const { what, to } = it;
    const moved = makeMove(area, it, wasFilled);
    if (moved === undefined) return;
    const { made, stored } = moved;
    const name = isolated(nameOf);
    const text = `Moved ${movedWords(made.before, what, name)} ${landedWords(made, what, to, name)}.`;
    const told = () => {
      if (!canUndo(area, made)) return;
      if (said) announce(said);
      else tellOf(made, text, () => undo(made));
    };
    void tell(stored.then(told));
    const { after: now } = made;
    const stack = "stack" in what ? stackOf(now, what.stack) : undefined;
    const into = "tab" in what ? stackWith(now, what.tab) : stack;
    // A pane that went into another one is that one now.
    area.use((into ?? ("stack" in to ? { id: to.stack } : { id: inUse })).id);
  };

  // What is on its way, and whether its pane has filled the area.
  const [held, setHeld] = useState<Held & { wasFilled: boolean }>();
  const grab = useGrab((next) => {
    if (isNarrow)
      toast({ text: "Make the window wider to see and arrange the panes." });
    else setHeld({ ...next, wasFilled: filled !== undefined });
  });
  const drop = (it: Move) => {
    const { what } = it;
    const front =
      "tab" in what ? what.tab : stackOf(layout, what.stack)?.active;
    area.together(() => {
      move(it, { wasFilled: held?.wasFilled ?? false });
      // As after a click on it.
      if (front) show({ id: front }, true);
    });
    setHeld(undefined);
  };
  const putBack = () => {
    if (held?.wasFilled) area.fill(true);
    setHeld(undefined);
    const what = held?.what;
    const home =
      what &&
      ("tab" in what
        ? stackWith(layout, what.tab)
        : stackOf(layout, what.stack));
    // Another window can have closed it meanwhile.
    announce(home ? "Put back." : "It is no longer there.");
  };

  const shut = (stack: string) => {
    void tell(area.change((now) => closePane(now, stack)?.layout));
    announce("The pane is closed. Its tabs are in the one beside it.");
  };

  const fill = () => {
    if (isNarrow || stacks.length < 2) {
      toast({ text: "There is only one pane, and it fills the area." });
      return;
    }
    area.fill(filled === undefined);
    announce(
      filled === undefined
        ? "This pane fills the area. The others go on behind it."
        : "All panes are shown.",
    );
  };

  const startRenaming = (tab: LayoutTab) => {
    if (!kindOf(tab.kind)?.rename || tab.ref === null) {
      toast({ text: "This tab is called by the name of what is in it." });
      return;
    }
    const from = keyboardAt(tab);
    show(tab, false);
    setRenaming({ tab: tab.id, from });
  };
  const keepOpen = (tab: LayoutTab) =>
    void tell(area.change((now) => keepFile(now, tab), { again: true }));
  const rename = (tab: LayoutTab, name: string | undefined) => {
    setRenaming(undefined);
    if (name !== undefined && tab.ref !== null)
      void tell(Promise.resolve(kindOf(tab.kind)?.rename?.(tab.ref, name)));
    // Whoever clicked somewhere else is there already.
    requestAnimationFrame(() => {
      if (document.activeElement !== document.body) return;
      if (renaming?.from === "panel") area.turnTo(tab);
      else focusTab(idOf(tab));
    });
  };

  const take = async ({ kind, ref }: ProgramElsewhere) => {
    const stack = area.state().inUse;
    try {
      await area.ask(({ version }) =>
        call("work_layout.take", {
          kind,
          ref,
          place,
          stack,
          base_version: version,
        }),
      );
    } catch (error) {
      if (!hasCode(error, "tab_elsewhere")) throw error;
      // Only whoever asks for it hears where it is.
      const found = await call("work_layout.find", { kind, ref });
      const where = sessionOf(found.place);
      if (where === undefined) throw error;
      const name = fullName(factsOf(kind, ref));
      toast({
        text: `\u2068${name}\u2069 is open in \u2068${where}\u2069. Go there, or close its tab there first.`,
      });
      return;
    }
    const now = area.state().layout;
    const tab = now && tabFor(now, { kind, ref });
    if (tab) await area.goTo(tab.id, true);
  };

  const goTowards = (side: Side) => {
    if (isNarrow) return;
    const { panes } = placePanes(layout, room);
    const next = paneTowards(panes, inUse, side);
    const tab = next === undefined ? undefined : frontOf(stackOf(layout, next));
    if (tab) show(tab, true);
  };

  /** At the row of the pane in use, for what a key opens. */
  const atRow = (selector: string): Anchor =>
    anchorOf(
      section.current?.querySelector(`.tab-bar[data-in-use] ${selector}`) ??
        section.current?.querySelector(".tab-bar[data-in-use]"),
    );
  const openMoveTo = (what: Moved, at?: Anchor) =>
    open({ is: "move", at: at ?? atRow("[aria-selected=true]"), what });

  const inRow = shown.panes.find(({ stack }) => stack.id === inUse)?.stack.tabs;
  const step = (by: -1 | 1) => {
    if (!inRow || !front || inRow.length < 2) return;
    const at = inRow.findIndex(({ id }) => id === front.id);
    const next = inRow[(at + by + inRow.length) % inRow.length] as LayoutTab;
    const isInRow = keyboardAt(front) === "row";
    show(next, !isInRow);
    if (isInRow) focusTab(idOf(next));
  };
  /** Those on the screen, from the first pane to the last. */
  const inReach = shown.panes.flatMap(({ stack }) => stack.tabs);
  const goToNumber = (at: number) => {
    const tab = inReach.at(at);
    if (!tab) return;
    const isInRow = front !== undefined && keyboardAt(front) === "row";
    show(tab, !isInRow);
    if (isInRow) focusTab(idOf(tab));
  };
  const reorder = (by: -1 | 1) => {
    const to = front && !isNarrow && stepInRow(layout, front.id, by);
    if (to)
      move(
        { what: { tab: front.id }, to, ids: newIds() },
        { said: `Moved one place ${by < 0 ? "earlier" : "later"}.` },
      );
  };

  const act: Record<AreaAction, () => void> = {
    tab_1: () => goToNumber(0),
    tab_2: () => goToNumber(1),
    tab_3: () => goToNumber(2),
    tab_4: () => goToNumber(3),
    tab_5: () => goToNumber(4),
    tab_6: () => goToNumber(5),
    tab_7: () => goToNumber(6),
    tab_8: () => goToNumber(7),
    last_tab: () => goToNumber(-1),
    new_terminal: () => start("pane_in_use"),
    new_run: () => startTool(usualTool),
    split_right: () => start("split_right"),
    split_below: () => start("split_below"),
    close_tab: () => front && close(front),
    rename: () => front && startRenaming(front),
    move_to: () => {
      if (isNarrow)
        toast({ text: "Make the window wider to see and arrange the panes." });
      else if (front) openMoveTo({ tab: front.id });
    },
    fill,
    earlier_tab: () => step(-1),
    later_tab: () => step(1),
    move_earlier: () => reorder(-1),
    move_later: () => reorder(1),
    pane_left: () => goTowards("left"),
    pane_right: () => goTowards("right"),
    pane_above: () => goTowards("top"),
    pane_below: () => goTowards("bottom"),
    // At once, because the next key can come before the next frame.
    tab_row: () => front && document.getElementById(idOf(front))?.focus(),
    list: () => open({ is: "list", at: atRow(".tab-more"), start: undefined }),
  };
  useKeys(act, front !== undefined);
  const showsNumbers = useHeldCommand();

  // The keyboard ----------------------------------------------------------------

  // At once too. A frame later the keyboard can be in a terminal again, when the
  // question about another one is closed meanwhile, and would be taken from there.
  const { onFocus, onBlur } = useKeptFocus(turned, () => {
    if (front) document.getElementById(idOf(front))?.focus();
  });
  const panels = usePanels(layout, shown.panes);
  const turnsOf = useTurns(turned, panels);

  // Parts of the page -------------------------------------------------------------

  const tabOf = (id: string) => tabsOf(layout).find((tab) => tab.id === id);
  const paneNames = (split: string): string => {
    const found = splitOf(layout, split);
    if (found === undefined) return "";
    const [a, b] = [stacksOf(found.a).at(-1), stacksOf(found.b)[0]].map(
      frontOf,
    );
    return `Size of ${a ? nameOf(a) : "one pane"} and ${b ? nameOf(b) : "the other"}`;
  };
  // The last step can come before the page is drawn with the one before it.
  const size = (to: { id: string; ratio: number } | undefined) => {
    sized.current = to;
    setSizing(to);
  };
  const keep = () => {
    if (sized.current === undefined) return;
    const { id, ratio } = sized.current;
    void tell(area.change((now) => withRatio(now, id, ratio)));
    size(undefined);
  };
  const isHidden = (stack: LayoutStack) =>
    !shown.panes.some((pane) => pane.stack.id === stack.id);
  const waitsBehind =
    filled === undefined
      ? undefined
      : stacks
          .filter(isHidden)
          .flatMap(({ tabs }) => tabs)
          .find(waits);

  const othersWait = waitsBehind && draw(waitsBehind).mark;
  /** For whatever shows beforehand what a move would do. */
  const view: PreviewProps = {
    layout,
    panes: shown.panes,
    room,
    isFilled: filled !== undefined && !isNarrow,
    othersWait,
    used,
    draw,
  };

  const tip = tips.open && tabOf(tips.open.id);
  const tipTab = tip && draw(tip);
  const menuTab = overlay?.is === "tab" ? tabOf(overlay.tab) : undefined;
  const Closing = closing && kindOf(closing.tab.kind)?.Closing;
  /** This one, and not one that was opened since. */
  const closeOverlay = () =>
    setOverlay((now) => (now?.number === overlay?.number ? undefined : now));

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: it only hears where the keyboard is.
    <div
      className="work-panes"
      onFocus={onFocus}
      onBlur={onBlur}
      data-moving={sizing ? "" : undefined}
    >
      {shown.panes.map(({ stack, rect }, at) => (
        // biome-ignore lint/a11y/noStaticElementInteractions: it only hears which pane is in use.
        <div
          key={stack.id}
          className="work-row"
          data-stack={stack.id}
          style={{ ...rowBox(rect), ...turnOf(at, "row") }}
          onFocus={() => {
            if (!isNarrow) area.use(stack.id);
          }}
        >
          <TabRow
            stack={stack}
            tabs={stack.tabs.map(draw)}
            used={used}
            width={rect.width}
            isInUse={stack.id === inUse}
            isFilled={view.isFilled}
            othersWait={othersWait}
            renaming={renaming?.tab}
            tip={tips.open && { id: tipId, tab: tips.open.id }}
            idOf={idOf}
            tips={tips}
            keyOf={({ id }) =>
              keyOfTab(
                inReach.findIndex((tab) => tab.id === id),
                inReach.length,
              )
            }
            showsNumbers={showsNumbers}
            show={show}
            close={close}
            menu={stack.id === inUse ? overlay?.is : undefined}
            openMenu={(what, at, tab, startAt) => {
              if (!isNarrow) area.use(stack.id);
              if (what === "new") open({ is: "new", at });
              else if (what === "list")
                open({ is: "list", at, start: startAt });
              else if (tab) open({ is: "tab", at, tab: tab.id });
            }}
            startRenaming={startRenaming}
            keep={keepOpen}
            rename={rename}
            showAll={fill}
            grab={grab}
            canMove={stacks.length > 1 && !isNarrow}
            held={held?.what}
          />
        </div>
      ))}
      {shown.dividers.map((divider: Divider) => (
        <DividerLine
          key={divider.id}
          divider={divider}
          label={paneNames(divider.id)}
          move={(ratio) => {
            const to = withRatio(stored, divider.id, ratio);
            size({
              id: divider.id,
              ratio: splitOf(to, divider.id)?.ratio ?? ratio,
            });
          }}
          keep={keep}
          cancel={() => size(undefined)}
          equalise={() => {
            size(undefined);
            void tell(area.change((now) => equalise(now, divider.id)));
          }}
        />
      ))}
      {panels.map(({ tab, thing, rect, at }) => {
        const each = draw(tab);
        const turns = turnsOf(thing);
        return (
          <PanelFrame
            key={thing}
            id={idOf(tab, "panel")}
            label={each.spoken}
            rect={rect}
            at={at}
            turned={turns}
            use={() => {
              const stack = stackWith(layout, tab.id);
              if (stack) area.use(stack.id);
            }}
          >
            {/* The frame of the window belongs to the tab that the user is in. */}
            <SlotGate open={tab.id === front?.id}>
              <Panel
                each={each}
                place={place}
                project={project}
                shown={rect !== undefined}
                held={
                  isBesideSized || sizing !== undefined || held !== undefined
                }
                turned={turns}
                close={canClose(each.facts) ? () => close(tab) : undefined}
              />
            </SlotGate>
          </PanelFrame>
        );
      })}
      {front === undefined && <div className="work-empty">{empty}</div>}
      {held && (
        <DragLayer
          key={held.ids.stack}
          held={held}
          section={section}
          {...view}
          nameOf={nameOf}
          showAll={() => area.fill(false)}
          drop={drop}
          cancel={putBack}
        />
      )}

      {tipTab && tips.open && (
        <Tip at={tips.open.element} id={tipId} stay={tips.stay} out={tips.out}>
          <bdi>{tipTab.facts.given?.all ?? fullName(tipTab.facts)}</bdi>
          <TipLine each={tipTab} />
        </Tip>
      )}
      {overlay?.is === "new" && (
        <NewMenu
          key={overlay.number}
          at={overlay.at}
          project={project}
          isNarrow={isNarrow}
          layout={layout}
          session={
            place !== "home" && "session" in place ? place.session : undefined
          }
          open={() => start("pane_in_use")}
          usualTool={usualTool}
          startTool={startTool}
          goOn={goOn}
          plan={
            place !== "home" && "session" in place
              ? () => openPlan(place.session)
              : undefined
          }
          take={(program) => void tell(take(program))}
          close={closeOverlay}
        />
      )}
      {overlay?.is === "tab" && menuTab && (
        <TabMenu
          key={overlay.number}
          at={overlay.at}
          each={draw(menuTab)}
          hasOthers={stacks.length > 1}
          isFilled={filled !== undefined}
          isNarrow={isNarrow}
          close={closeOverlay}
          act={{
            rename: () => startRenaming(menuTab),
            keep: () => keepOpen(menuTab),
            splitRight: () => start("split_right"),
            splitBelow: () => start("split_below"),
            moveTo: () => openMoveTo({ tab: menuTab.id }, overlay.at),
            movePane: () => {
              const stack = stackWith(layout, menuTab.id);
              if (stack) openMoveTo({ stack: stack.id }, overlay.at);
            },
            fill,
            close: () => close(menuTab),
            closePane: () => {
              const stack = stackWith(layout, menuTab.id);
              if (stack) shut(stack.id);
            },
          }}
        />
      )}
      {overlay?.is === "list" && (
        <TabList
          key={overlay.number}
          at={overlay.at}
          layout={layout}
          draw={draw}
          current={front?.id}
          start={overlay.start}
          go={(tab) => show(tab, true)}
          close={closeOverlay}
        />
      )}
      {overlay?.is === "move" && (
        <MoveTo
          key={overlay.number}
          at={overlay.at}
          what={overlay.what}
          view={view}
          nameOf={nameOf}
          move={move}
          close={closeOverlay}
        />
      )}
      {closing && Closing && closing.tab.ref !== null && (
        <Closing
          key={closing.tab.id}
          id={closing.tab.ref}
          facts={facts(closing.tab.kind, closing.tab.ref)}
          why={closing.why}
          remove={() => remove(closing.tab)}
          done={() => {
            setClosing(undefined);
            const now = area.state().layout;
            if (now && tabFor(now, closing.tab) === undefined)
              settle(closing.from);
          }}
        />
      )}
    </div>
  );
}

/** At the top of its pane. What is in the tabs is below it: see panels.tsx. */
const rowBox = ({ x, y, width }: Rect) => ({
  marginInlineStart: x,
  marginBlockStart: y,
  width,
});

function TipLine({ each: { mark, facts } }: { each: DrawnTab }) {
  const text =
    sentenceOn(mark) ?? (facts.over ? `It ${endedWords(facts)}.` : undefined);
  const lines = [facts.given && saidBy(facts.given.by), text];
  return lines
    .filter((line) => line !== undefined)
    .map((line) => (
      <span key={line} className="soft">
        {line}
      </span>
    ));
}
