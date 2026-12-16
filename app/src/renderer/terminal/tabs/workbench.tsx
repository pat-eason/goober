// A row of tabs with what is in them. A page says which tabs there are and what
// each kind of them looks like; this knows nothing of terminals.
//
//   const HANDOFF: TabKind = { kind: "handoff", Label, Panel };
//   const place = `session/${id}`;
//   const shells = useShells(place, project);
//   <Workbench
//     place={place}
//     label="Build"
//     kinds={[HANDOFF, SHELL]}
//     tabs={[{ kind: "handoff", id }, ...shells.tabs]}
//     open={shells.open}
//   />
//
// `showTab(place, tab)` turns to one of them from anywhere.

import {
  type ComponentType,
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { PlusIcon, Problem, useAction } from "../../settings/parts/parts.tsx";
import { Icon } from "../../shell/icons.tsx";
import {
  keyOf,
  neighbour,
  setTabs,
  showTab,
  type Tab,
  useTabs,
} from "./layout.ts";
import "./tabs.css";

export interface TabKind {
  kind: string;
  /** In the tab itself. Short, and text alone. */
  Label: ComponentType<{ id: string }>;
  Panel: ComponentType<PanelProps>;
  /**
   * Given when the user can close one. It is drawn once the user wants to, and
   * asks first if something would be lost. It calls `done` in any case.
   */
  Closing?: ComponentType<{ id: string; done: () => void }>;
}

export interface PanelProps {
  id: string;
  /** It stays there when it is not shown, so nothing in it is lost. */
  shown: boolean;
  /** Grows each time the user turns to it and wants the keyboard in it. */
  turned: number;
  /** The same as the button on the tab. */
  close: () => void;
}

export function Workbench({
  place,
  label,
  kinds,
  tabs: now,
  open,
  empty,
}: {
  /** Which tabs belong together. Any name that is the same next time. */
  place: string;
  label: string;
  kinds: readonly TabKind[];
  /** The ones there are now, in the order that they start out in. */
  tabs: readonly Tab[];
  /** What the button at the end opens, with its name. */
  open?: { label: string; run: () => Promise<Tab> };
  /** Instead of a panel when there is no tab. */
  empty?: ReactNode;
}) {
  const keys = now.map(keyOf).join(" ");
  // biome-ignore lint/correctness/useExhaustiveDependencies: the keys say all of them.
  useEffect(() => setTabs(place, now), [place, keys]);
  const { layout, turned } = useTabs(place);
  const { tabs, shown } = layout;
  const [closing, setClosing] = useState<Tab>();
  const opening = useAction();
  const id = useId();
  const row = useRef<HTMLDivElement>(null);

  const focusTab = () =>
    row.current?.querySelector<HTMLElement>("[aria-selected=true]")?.focus();
  const openOne = () => {
    if (open)
      void opening.run(async () => showTab(place, await open.run(), true));
  };
  const kindOf = (tab: Tab) => kinds.find(({ kind }) => kind === tab.kind);

  /** Command is never for a program: see emulator/view.ts. */
  const onKeyDown = (event: KeyboardEvent) => {
    if (!event.metaKey || event.ctrlKey || event.altKey) return;
    const step = { BracketLeft: -1, BracketRight: 1 }[event.code];
    if (event.shiftKey && step !== undefined) {
      const next = neighbour(layout, step);
      if (next) showTab(place, next, true);
    } else if (!event.shiftKey && event.key === "ArrowUp") focusTab();
    else if (!event.shiftKey && event.key === "t" && open) openOne();
    else return;
    event.preventDefault();
  };

  /** On a tab. The arrows go along the row and show what they come to. */
  const onTabKey = (event: KeyboardEvent, tab: Tab) => {
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    const ways: Record<string, Tab | undefined> = {
      ArrowLeft: neighbour(layout, -1),
      ArrowRight: neighbour(layout, 1),
      Home: tabs[0],
      End: tabs.at(-1),
    };
    const to = ways[event.key];
    if (to) {
      showTab(place, to);
      requestAnimationFrame(focusTab);
    } else if (event.key === "Enter" || event.key === "ArrowDown")
      showTab(place, tab, true);
    else if (event.key === "Delete" && kindOf(tab)?.Closing) setClosing(tab);
    else return;
    event.preventDefault();
  };

  const Closing = closing && kindOf(closing)?.Closing;
  return (
    <section className="workbench" aria-label={label} onKeyDown={onKeyDown}>
      <div className="tab-bar">
        <div
          ref={row}
          className="tab-row"
          role="tablist"
          aria-label={label}
          data-tour-part="build-files-tabs"
        >
          {tabs.map((tab) => {
            const kind = kindOf(tab);
            const key = keyOf(tab);
            if (kind === undefined) return null;
            const isShown = key === shown;
            return (
              <div key={key} className="tab" role="presentation">
                <button
                  type="button"
                  role="tab"
                  id={`${id}${key}`}
                  aria-selected={isShown}
                  aria-controls={`${id}${key}-panel`}
                  aria-keyshortcuts={kind.Closing ? "Delete" : undefined}
                  tabIndex={isShown ? 0 : -1}
                  onClick={() => showTab(place, tab, true)}
                  onKeyDown={(event) => onTabKey(event, tab)}
                >
                  <kind.Label id={tab.id} />
                </button>
                {kind.Closing && (
                  // The Delete key does the same, so this is for the mouse.
                  <button
                    type="button"
                    className="tab-close"
                    aria-hidden="true"
                    tabIndex={-1}
                    title="Close"
                    onClick={() => setClosing(tab)}
                  >
                    <Icon>
                      <path d="M4.500 4.500l7 7M11.500 4.500l-7 7" />
                    </Icon>
                  </button>
                )}
              </div>
            );
          })}
        </div>
        {open && (
          <button
            type="button"
            className="tab-open"
            aria-label={open.label}
            aria-keyshortcuts="Meta+T"
            aria-disabled={opening.busy || undefined}
            title={`${open.label} (\u{2318}T)`}
            onClick={openOne}
          >
            <PlusIcon />
          </button>
        )}
        <span className="tab-hint" aria-hidden="true">
          {"\u{2318}\u{2191} leaves the terminal"}
        </span>
      </div>
      {opening.problem !== undefined && <Problem>{opening.problem}</Problem>}
      {tabs.length === 0 && <div className="tab-empty">{empty}</div>}
      <Panels
        {...{ id, tabs, shown, turned, kindOf }}
        close={(tab) => setClosing(tab)}
      />
      {closing && Closing && (
        <Closing
          key={keyOf(closing)}
          id={closing.id}
          done={() => {
            setClosing(undefined);
            requestAnimationFrame(() => {
              if (document.activeElement === document.body) focusTab();
            });
          }}
        />
      )}
    </section>
  );
}

/** Every panel that was shown so far. The others are not made before that. */
function Panels({
  id,
  tabs,
  shown,
  turned,
  kindOf,
  close,
}: {
  id: string;
  tabs: readonly Tab[];
  shown: string | undefined;
  turned: Readonly<Record<string, number>>;
  kindOf: (tab: Tab) => TabKind | undefined;
  close: (tab: Tab) => void;
}) {
  const [seen, setSeen] = useState<ReadonlySet<string>>(new Set());
  if (shown !== undefined && !seen.has(shown))
    setSeen(new Set([...seen, shown]));
  return tabs.map((tab) => {
    const key = keyOf(tab);
    const Panel = kindOf(tab)?.Panel;
    if (Panel === undefined || !seen.has(key)) return null;
    return (
      <div
        key={key}
        className="tab-panel"
        role="tabpanel"
        id={`${id}${key}-panel`}
        aria-labelledby={`${id}${key}`}
        hidden={key !== shown}
      >
        <Panel
          id={tab.id}
          shown={key === shown}
          turned={turned[key] ?? 0}
          close={() => close(tab)}
        />
      </div>
    );
  });
}
