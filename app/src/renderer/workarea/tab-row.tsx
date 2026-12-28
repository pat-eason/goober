// The row of tabs of one pane. What is in it at which width is decided in
// layout/tab-row.ts. This measures the names and draws the result.

import {
  type LayoutStack,
  type LayoutTab,
  LIMITS,
  type WaitingMark,
} from "@goober/protocol";
import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { PlusIcon } from "../settings/parts/parts.tsx";
import { Icon, MoreIcon } from "../shell/icons.tsx";
import { watchTokens } from "../shell/tokens/watch.ts";
import type { Grab } from "./drag/drag.tsx";
import { type Action, KEYS, shortcutOf, signsOf } from "./keys.ts";
import { KindIcon } from "./kinds/icon.tsx";
import type { TabFacts } from "./kinds/kinds.ts";
import type { Moved } from "./layout/plan-drop.ts";
import { fitTabs, type RowSizes, type ShownTab } from "./layout/tab-row.ts";
import { type Anchor, anchorOf } from "./menu.tsx";
import { StateMark } from "./state-mark.tsx";
import { Tip, type Tips } from "./tooltip.tsx";
import { countOf } from "./words.ts";

/** A tab with everything that there is to say about it. */
export interface DrawnTab {
  tab: LayoutTab;
  facts: TabFacts;
  mark: WaitingMark | undefined;
  /** For a screen reader, with its kind and state. */
  spoken: string;
}

export interface RowProps {
  stack: LayoutStack;
  tabs: readonly DrawnTab[];
  /** Ids of tabs, the one used last first. */
  used: readonly string[];
  width: number;
  isInUse: boolean;
  /** The pane fills the area and others are behind it. */
  isFilled: boolean;
  /** Of one in a pane behind it that waits for the user. */
  othersWait: WaitingMark | undefined;
  renaming: string | undefined;
  idOf: (tab: LayoutTab, part?: "panel") => string;
  /** The tooltip that is there, and the id of the tab that it is about. */
  tip: { id: string; tab: string } | undefined;
  tips: Omit<Tips, "open" | "stay">;
  /** The key that leads to it, over all panes. */
  keyOf: (tab: LayoutTab) => Action | undefined;
  /** The user holds Command to see them. */
  showsNumbers: boolean;
  show: (tab: LayoutTab, keyboard: boolean) => void;
  close: (tab: LayoutTab) => void;
  /** The one that is open for this pane. */
  menu: string | undefined;
  openMenu: (
    what: "new" | "tab" | "list",
    at: Anchor,
    tab?: LayoutTab,
    start?: string,
  ) => void;
  startRenaming: (tab: LayoutTab) => void;
  /** A file that was only looked at stays from now on. */
  keep: (tab: LayoutTab) => void;
  rename: (tab: LayoutTab, name: string | undefined) => void;
  showAll: () => void;
  /** Take hold of something, which can be the beginning of a drag. */
  grab: Grab;
  /** There is another place for the pane as a whole. */
  canMove: boolean;
  /** It is on its way somewhere. */
  held: Moved | undefined;
}

// In pixels, and the style sheet gets them from here.
const ICON = 34;
const GAP = 7;
const CLOSE = 18;
const BUTTON = 28;
const MARGIN = 6;
const NAME_FIELD = 150;
/** On both sides of the number of hidden tabs. */
const BESIDE_COUNT = 26;
/** For what a browser rounds in another way than its canvas. */
const SPARE = 1;
const LONG_NAME = 230;

export function TabRow(props: RowProps) {
  const { stack, tabs, used, width, isInUse, isFilled, renaming } = props;
  const row = useRef<HTMLDivElement>(null);
  const measure = useMeasure(row);

  const over = measure("ended", "soft") + GAP;
  const sizes: RowSizes = {
    icon: ICON,
    gap: GAP,
    close: CLOSE,
    longName: Math.round(LONG_NAME * measure.scale),
    more: measure(countOf(tabs.length, "more", "more")) + ICON,
    count: measure(`+${tabs.length}`) + BESIDE_COUNT,
  };
  const all = isFilled ? measure(ALL_PANES) + ICON : 0;
  const fitted = fitTabs(
    tabs.map(({ tab, facts, mark }) => {
      const tail = facts.tail === undefined ? 0 : measure(facts.tail);
      const isNamed = renaming === tab.id;
      return {
        id: tab.id,
        name: isNamed ? NAME_FIELD : measure(facts.name),
        short: isNamed
          ? NAME_FIELD
          : measure(`${facts.name.slice(0, SHORT)}\u2026`),
        after: isNamed ? 0 : tail + (facts.over ? over : 0),
        closes: tab.id === stack.active && canClose(facts),
        waits: mark !== undefined && "waiting" in mark,
      };
    }),
    used,
    stack.active,
    width - 2 * MARGIN - 2 * BUTTON - all,
    sizes,
  );
  const hidden = new Set(fitted.hidden);
  // A name is written with all the room of a narrow pane, if it needs that.
  const field = ICON + GAP + NAME_FIELD;
  const named = fitted.tabs.find(({ id }) => id === renaming);
  const isAlone = named !== undefined && named.width < field;
  const shown = isAlone
    ? [{ ...named, width: Math.min(field, width - 2 * MARGIN) }]
    : fitted.tabs;

  const byId = new Map(tabs.map((each) => [each.tab.id, each]));
  const waiting = tabs.filter(
    ({ tab, mark }) => hidden.has(tab.id) && mark && "waiting" in mark,
  );
  const front = tabs.find(({ tab }) => tab.id === stack.active);
  const style = {
    "--tab-icon": `${ICON}px`,
    "--tab-gap": `${GAP}px`,
    "--tab-close": `${CLOSE}px`,
    "--tab-button": `${BUTTON}px`,
    "--tab-margin": `${MARGIN}px`,
  } as CSSProperties;

  /** Along the row, and what the keyboard comes to is shown. */
  const onTabKey = (event: KeyboardEvent, { tab }: DrawnTab) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const at = tabs.findIndex((each) => each.tab.id === tab.id);
    const ways: Record<string, DrawnTab | undefined> = {
      ArrowLeft: tabs[at - 1] ?? tabs.at(-1),
      ArrowRight: tabs[at + 1] ?? tabs[0],
      Home: tabs[0],
      End: tabs.at(-1),
    };
    const to = ways[event.key]?.tab;
    if (to) {
      props.show(to, false);
      focusTab(props.idOf(to));
    } else if (event.key === "Enter" || event.key === "ArrowDown")
      props.show(tab, true);
    else if (event.key === "Delete" || event.key === "Backspace")
      props.close(tab);
    else if (event.key === "F2") props.startRenaming(tab);
    else if (event.key === "F10" && event.shiftKey)
      props.openMenu("tab", anchorOf(event.currentTarget), tab);
    else return;
    event.preventDefault();
  };

  const isHeld =
    props.held && "stack" in props.held && props.held.stack === stack.id;
  return (
    <div
      className="tab-bar"
      data-in-use={isInUse || undefined}
      data-held={isHeld || undefined}
      ref={row}
      style={style}
    >
      {shown.length > 0 && (
        <div
          className="tab-row"
          role="tablist"
          aria-label={`Pane with ${countOf(tabs.length, "tab", "tabs")}`}
          data-tour-part="build-files-tabs"
        >
          {shown.map((it) => {
            const each = byId.get(it.id);
            return (
              each && (
                <Tab
                  key={it.id}
                  {...each}
                  shown={it}
                  isFront={it.id === stack.active}
                  isNamed={it.id === renaming}
                  onKeyDown={(event) => onTabKey(event, each)}
                  row={props}
                />
              )
            );
          })}
        </div>
      )}
      {hidden.size > 0 && !isAlone && (
        <RowButton
          className="tab-more"
          label={
            countOf(hidden.size, "more tab", "more tabs") +
            (waiting.length > 0
              ? `, ${countOf(waiting.length, "is", "are")} waiting for you`
              : "")
          }
          title={`All open tabs ${signsOf("list")}`}
          keys="list"
          isOpen={props.menu === "list"}
          onClick={(at) =>
            props.openMenu("list", at, undefined, [...hidden][0])
          }
        >
          {fitted.isTight
            ? `+${hidden.size}`
            : countOf(hidden.size, "more", "more")}
          <StateMark mark={waiting[0]?.mark} />
        </RowButton>
      )}
      {/* The rest of the row belongs to its pane, as in every other app: a click
          goes there, and a drag takes the pane along. The keyboard has the tabs
          and the menu for it. */}
      {/* biome-ignore lint/a11y/noStaticElementInteractions: see above. */}
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: see above. */}
      <div
        className="tab-rest"
        data-moves={props.canMove || undefined}
        title={props.canMove ? "Drag to move this pane" : undefined}
        onPointerDown={(event) => {
          if (props.canMove) props.grab({ stack: stack.id }, event);
        }}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => front && props.show(front.tab, true)}
      >
        <span className="tab-hint" aria-hidden="true">
          {`${signsOf("tab_row")} leaves the terminal`}
        </span>
      </div>
      <div className="tab-tools" hidden={isAlone}>
        {isFilled && (
          <RowButton
            className="tab-more"
            label={
              props.othersWait
                ? `${ALL_PANES}, something there is waiting for you`
                : ALL_PANES
            }
            title={`Show all panes ${signsOf("fill")}`}
            keys="fill"
            onClick={props.showAll}
          >
            {ALL_PANES}
            <StateMark mark={props.othersWait} />
          </RowButton>
        )}
        <RowButton
          label="New tab"
          isOpen={props.menu === "new"}
          onClick={(at) => props.openMenu("new", at)}
        >
          <PlusIcon />
        </RowButton>
        {front && (
          <RowButton
            label="More for this tab"
            isOpen={props.menu === "tab"}
            onClick={(at) => props.openMenu("tab", at, front.tab)}
          >
            <MoreIcon />
          </RowButton>
        )}
      </div>
    </div>
  );
}

/** Letters of a name that say something. */
const SHORT = 8;
/** The way back, in words, because the others can't be seen. */
const ALL_PANES = "All panes";

export const canClose = ({ closes }: TabFacts): boolean =>
  closes === "at_once" || closes === "asks";

/** Once the page is drawn again. */
export const focusTab = (id: string): void => {
  requestAnimationFrame(() => document.getElementById(id)?.focus());
};

function RowButton({
  label,
  title = label,
  className = "tab-button",
  keys,
  isOpen,
  onClick,
  children,
}: {
  label: string;
  title?: string;
  className?: string;
  /** Those that do the same. */
  keys?: Action;
  /** Whether its menu is, if it has one. */
  isOpen?: boolean;
  onClick: (at: Anchor) => void;
  children: ReactNode;
}) {
  const closes = useRef(false);
  return (
    <button
      type="button"
      className={className}
      aria-label={label}
      aria-haspopup={isOpen === undefined ? undefined : "menu"}
      aria-expanded={isOpen}
      aria-keyshortcuts={keys && shortcutOf(keys)}
      title={title}
      // The browser closes a menu at any click outside of it, so also at this
      // one, which would open it again.
      onPointerDown={() => {
        closes.current = isOpen === true;
      }}
      onClick={({ currentTarget }) => {
        if (!closes.current) onClick(anchorOf(currentTarget));
        closes.current = false;
      }}
    >
      {children}
    </button>
  );
}

function Tab({
  tab,
  facts,
  mark,
  spoken,
  shown,
  isFront,
  isNamed,
  onKeyDown,
  row,
}: DrawnTab & {
  shown: ShownTab;
  isFront: boolean;
  isNamed: boolean;
  onKeyDown: (event: KeyboardEvent) => void;
  row: RowProps;
}) {
  const isHeld = row.held && "tab" in row.held && row.held.tab === tab.id;
  const closes = canClose(facts) && shown.width >= ICON + CLOSE;
  // What its name leaves out, or what its mark means, or who has said it.
  const hasMore =
    shown.name !== "whole" || mark !== undefined || facts.given !== undefined;
  const key = row.keyOf(tab);
  const inside = (
    <>
      <span className="tab-icon">
        {/* In its place, so that no tab moves. */}
        {key && row.showsNumbers ? (
          <span className="tab-number" aria-hidden="true">
            {KEYS[key].key}
          </span>
        ) : (
          <KindIcon kind={tab.kind} />
        )}
        <StateMark mark={mark} works={facts.works} />
      </span>
      {shown.name !== "none" && !isNamed && (
        <>
          <span className="tab-name">
            <bdi>{facts.name}</bdi>
          </span>
          {facts.tail !== undefined && (
            <span className="tab-tail">{facts.tail}</span>
          )}
          {/* The space is for whoever reads the text in one piece. */}{" "}
          {facts.over && <span className="tab-over">ended</span>}
        </>
      )}
    </>
  );
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: the tab in it has the same for the keyboard.
    <div
      className="tab"
      role="presentation"
      data-tab={tab.id}
      data-front={isFront || undefined}
      data-over={facts.over || undefined}
      data-preview={tab.flags?.preview || undefined}
      data-held={isHeld || undefined}
      style={{ width: shown.width }}
      onContextMenu={(event) => {
        event.preventDefault();
        const at = { x: event.clientX, y: event.clientY, width: 0, height: 0 };
        row.openMenu("tab", at, tab);
      }}
      onPointerEnter={(event) => row.tips.enter(tab.id, event)}
      onPointerMove={({ currentTarget }) => {
        if (hasMore && !isNamed) row.tips.over(tab.id, currentTarget);
      }}
      onPointerLeave={row.tips.out}
      onPointerDown={() => row.tips.used(tab.id)}
      // The keyboard stays where it is until there is a click, because this can
      // be the beginning of a drag. A program can ask to be told who has it.
      onMouseDown={(event) => {
        if (!isNamed) event.preventDefault();
      }}
    >
      {isNamed ? (
        <span className="tab-open">
          {inside}
          <NameField
            start={facts.name + (facts.tail ?? "")}
            done={(name) => row.rename(tab, name)}
          />
        </span>
      ) : (
        <button
          type="button"
          role="tab"
          className="tab-open"
          id={row.idOf(tab)}
          aria-selected={isFront}
          aria-controls={row.idOf(tab, "panel")}
          aria-label={spoken}
          aria-keyshortcuts={key && shortcutOf(key)}
          aria-describedby={row.tip?.tab === tab.id ? row.tip.id : undefined}
          tabIndex={isFront ? 0 : -1}
          onPointerDown={(event) => row.grab({ tab: tab.id }, event)}
          onClick={() => row.show(tab, true)}
          onDoubleClick={() =>
            tab.flags?.preview ? row.keep(tab) : row.startRenaming(tab)
          }
          onKeyDown={(event) => {
            row.tips.used(tab.id);
            onKeyDown(event);
          }}
          onFocus={({ currentTarget }) => {
            if (hasMore && currentTarget.matches(":focus-visible"))
              row.tips.focus(tab.id, currentTarget);
          }}
          onBlur={({ currentTarget }) =>
            row.tips.blur(currentTarget.matches(":hover"))
          }
        >
          {inside}
        </button>
      )}
      {isFront && closes && !isNamed && (
        // The keyboard has a key for it, and this is for the mouse. So the
        // keyboard stays where it is.
        <button
          type="button"
          className="tab-close"
          aria-hidden="true"
          tabIndex={-1}
          title={`Close ${signsOf("close_tab")}`}
          onClick={() => row.close(tab)}
        >
          <Icon>
            <path d="M4.500 4.500l7 7M11.500 4.500l-7 7" />
          </Icon>
        </button>
      )}
    </div>
  );
}

/** The name in its place, as text to change. */
function NameField({
  start,
  done,
}: {
  start: string;
  /** Undefined leaves the name as it was. */
  done: (name: string | undefined) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const isDone = useRef(false);
  const finish = (name: string | undefined) => {
    if (isDone.current) return;
    isDone.current = true;
    // A name that Goober gave does not become the user's by looking at it.
    done(name === start ? undefined : name);
  };
  const [there, setThere] = useState<HTMLInputElement>();
  const help = useId();
  useEffect(() => {
    field.current?.select();
    setThere(field.current ?? undefined);
  }, []);
  return (
    <>
      <input
        ref={field}
        className="tab-field"
        style={{ width: NAME_FIELD }}
        aria-label="Name for this tab"
        aria-describedby={help}
        autoComplete="off"
        spellCheck={false}
        dir="auto"
        maxLength={LIMITS.name}
        defaultValue={start}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") finish(event.currentTarget.value);
          else if (event.key === "Escape") finish(undefined);
          else return;
          event.preventDefault();
        }}
        onBlur={({ currentTarget }) => finish(currentTarget.value)}
      />
      {there && (
        <Tip at={there} id={help}>
          <span>Enter to save, Esc to cancel.</span>
          <span className="soft">
            Leave it empty to get Goober's name back.
          </span>
        </Tip>
      )}
    </>
  );
}

type Measure = ((text: string, how?: "soft") => number) & { scale: number };

/** Pixels of a text as the row writes it. Another one when the look changes. */
function useMeasure(row: RefObject<HTMLElement | null>): Measure {
  const [look, setLook] = useState(0);
  useEffect(() => {
    const changed = () => setLook((now) => now + 1);
    const stop = watchTokens(changed);
    void document.fonts.ready.then(changed);
    return stop;
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: whatever has changed about the look.
  return useMemo(() => measureAs(row.current), [look, row]);
}

const canvas = document.createElement("canvas").getContext("2d");

function measureAs(row: HTMLElement | null): Measure {
  const { fontFamily, fontSize } = getComputedStyle(row ?? document.body);
  const known = new Map<string, number>();
  const measure = (text: string, how?: "soft") => {
    const font = `${how === "soft" ? 400 : 500} ${fontSize} ${fontFamily}`;
    const key = `${font} ${text}`;
    let width = known.get(key);
    if (width === undefined && canvas !== null) {
      canvas.font = font;
      width = Math.ceil(canvas.measureText(text).width) + SPARE;
      known.set(key, width);
    }
    return width ?? 0;
  };
  const scale = Number.parseFloat(fontSize) / 13.5;
  return Object.assign(measure, { scale });
}
