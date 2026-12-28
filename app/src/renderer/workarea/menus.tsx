// What the menus of the work area have in them. None of them answers a question
// of a coding tool: they take the user to the tab, and the answer is given there.

import type {
  CodingRun,
  LayoutNode,
  LayoutTab,
  Place,
  ProgramElsewhere,
} from "@goober/protocol";
import { useEffect, useState } from "react";
import { ago } from "../home/when.ts";
import { plainSession } from "../identifiers/names.tsx";
import { readAll, sessionsSettled } from "../nav/data/workspace.ts";
import { call } from "../shell/engine.ts";
import { useLooks } from "../tools/found.ts";
import { RUNNABLE, type Runnable, TOOL_NAMES } from "../tools/names.ts";
import { goesOn, useRuns } from "./data/runs.ts";
import { signsOf } from "./keys.ts";
import { nameOfRun } from "./kinds/coding-run.tsx";
import { KindIcon } from "./kinds/icon.tsx";
import { factsOf, fullName, kindOf } from "./kinds/kinds.ts";
import { stacksOf, tabFor } from "./layout/tree.ts";
import { type Anchor, Menu, type MenuGroup, type MenuItem } from "./menu.tsx";
import { useWayToAsked, WHAT_IT_WAS_ASKED } from "./plan/asked.ts";
import { StateMark } from "./state-mark.tsx";
import { canClose, type DrawnTab } from "./tab-row.tsx";
import { spokenEntry, stateWords } from "./words.ts";

/** The newest are enough. Older ones are in the list that the tool itself has. */
const MOST_ENDED = 4;

/**
 * What can be opened, what runs already without a tab here, and the conversations
 * with coding tools that can go on.
 */
export function NewMenu({
  at,
  project,
  session,
  layout,
  isNarrow,
  open,
  usualTool,
  startTool,
  goOn,
  plan,
  take,
  close,
}: {
  at: Anchor;
  project: string | undefined;
  session: string | undefined;
  layout: LayoutNode;
  isNarrow: boolean;
  open: () => void;
  /** The one that its key starts. */
  usualTool: Runnable;
  startTool: (tool: Runnable) => void;
  goOn: (run: CodingRun) => void;
  /** Undefined where there is none, which is everywhere but in a session. */
  plan: (() => void) | undefined;
  take: (program: ProgramElsewhere) => void;
  close: () => void;
}) {
  const [elsewhere, setElsewhere] = useState<readonly ProgramElsewhere[]>([]);
  useEffect(() => {
    let wanted = true;
    const params = project === undefined ? {} : { project_id: project };
    // What runs in a session that was closed a moment ago is among them.
    sessionsSettled()
      .then(() => call("work_layout.elsewhere", params))
      .then((found) => {
        if (wanted) setElsewhere(found);
      })
      // Without a connection there is nothing to take either.
      .catch(() => {});
    return () => {
      wanted = false;
    };
  }, [project]);
  const ended = [...useRuns().values()]
    .filter(
      (run) =>
        session !== undefined &&
        run.session_id === session &&
        run.can_resume &&
        !goesOn(run) &&
        tabFor(layout, { kind: "coding_run", ref: run.id }) === undefined,
    )
    .sort((a, b) => b.changed_at - a.changed_at)
    .slice(0, MOST_ENDED);
  return (
    <Menu
      at={at}
      label="New tab"
      close={close}
      groups={[
        {
          items: [
            {
              id: "terminal",
              name: "Terminal",
              icon: <KindIcon kind="terminal" />,
              action: "new_terminal",
              run: open,
            },
            ...(project === undefined
              ? []
              : RUNNABLE.map((tool) => toolItem(tool, usualTool, startTool))),
            ...(plan
              ? [
                  {
                    id: "plan",
                    name: "Plan",
                    icon: <KindIcon kind="plan" />,
                    run: plan,
                  },
                ]
              : []),
          ],
        },
        {
          title:
            project === undefined
              ? "Running elsewhere in your home folder"
              : "Running elsewhere in this project",
          items: elsewhere.map((program): MenuItem => {
            const { kind, ref, was } = program;
            const name = fullName(factsOf(kind, ref));
            const from = sessionOf(was);
            return {
              id: `${kind}/${ref}`,
              name: from === undefined ? name : `${name}, from ${from}`,
              shown: (
                <>
                  <bdi>{name}</bdi>
                  {from !== undefined && (
                    <span className="soft">
                      {" from "}
                      <bdi>{from}</bdi>
                    </span>
                  )}
                </>
              ),
              icon: <KindIcon kind={kind} named />,
              run: () => take(program),
            };
          }),
        },
        {
          title: "Go on with",
          items: ended.map((run): MenuItem => {
            const { name } = nameOfRun(run);
            const when = ago(run.changed_at, Date.now());
            return {
              id: `go on ${run.id}`,
              name: `${name}, ended ${when}`,
              shown: <bdi>{name}</bdi>,
              aside: when,
              icon: <KindIcon kind="coding_run" />,
              run: () => goOn(run),
            };
          }),
        },
      ]}
      note={
        isNarrow
          ? undefined
          : `${signsOf("split_right")} opens one to the right, ${signsOf("split_below")} below.`
      }
    />
  );
}

/** One that isn't there stays in its place, and the click says how to get it. */
function toolItem(
  tool: Runnable,
  usual: Runnable,
  start: (tool: Runnable) => void,
): MenuItem {
  const isMissing = useLooks.getState()[tool].found?.is === "missing";
  const name = TOOL_NAMES[tool];
  return {
    id: tool,
    name: isMissing ? `${name}, not found on this Mac` : name,
    icon: <KindIcon kind="coding_run" />,
    ...(isMissing
      ? { shown: <span className="soft">{name}</span>, aside: "Not found" }
      : {}),
    ...(tool === usual && !isMissing ? { action: "new_run" as const } : {}),
    run: () => start(tool),
  };
}

/** What the user knows it by, if it is a session. */
export function sessionOf(place: Place | null): string | undefined {
  if (place === null || place === "home" || !("session" in place))
    return undefined;
  const session = readAll("sessions").get(place.session);
  return plainSession(session, "an untitled session");
}

export interface TabActions {
  rename: () => void;
  keep: () => void;
  splitRight: () => void;
  splitBelow: () => void;
  moveTo: () => void;
  movePane: () => void;
  fill: () => void;
  close: () => void;
  closePane: () => void;
}

/** For one tab and the pane that it is in. */
export function TabMenu({
  at,
  each: { tab, facts },
  hasOthers,
  isFilled,
  isNarrow,
  act,
  close,
}: {
  at: Anchor;
  each: DrawnTab;
  /** There are other panes. */
  hasOthers: boolean;
  isFilled: boolean;
  isNarrow: boolean;
  act: TabActions;
  close: () => void;
}) {
  const kind = kindOf(tab.kind);
  const readAsked = useWayToAsked(tab.kind === "coding_run" ? tab.ref : null);
  const asked: MenuItem[] = readAsked
    ? [{ id: "asked", name: WHAT_IT_WAS_ASKED, run: readAsked }]
    : [];
  // With room for one pane only there is no beside, and nowhere to move to.
  const arrange: MenuItem[] = isNarrow
    ? []
    : [
        {
          id: "split_right",
          name: "New terminal to the right",
          action: "split_right",
          run: act.splitRight,
        },
        {
          id: "split_below",
          name: "New terminal below",
          action: "split_below",
          run: act.splitBelow,
        },
        {
          id: "move",
          name: "Move to\u2026",
          action: "move_to",
          run: act.moveTo,
        },
      ];
  if (!isNarrow && hasOthers)
    arrange.push(
      { id: "move_pane", name: "Move this pane to\u2026", run: act.movePane },
      {
        id: "fill",
        name: isFilled ? "Show all panes" : "Fill the area",
        action: "fill",
        run: act.fill,
      },
    );
  const ends: MenuItem[] = [];
  if (canClose(facts))
    ends.push({
      id: "close",
      name: "Close",
      action: "close_tab",
      run: act.close,
    });
  if (!isNarrow && hasOthers)
    ends.push({
      id: "close_pane",
      name: "Close this pane, keep its tabs",
      run: act.closePane,
    });
  const groups: MenuGroup[] = [
    {
      items:
        kind?.rename && tab.ref !== null
          ? [
              {
                id: "rename",
                name: "Rename",
                action: "rename",
                run: act.rename,
              },
              ...asked,
            ]
          : tab.flags?.preview
            ? [{ id: "keep", name: "Keep open", run: act.keep }]
            : [],
    },
    { items: arrange },
    { items: ends },
  ];
  const notes = [
    ...(canClose(facts) || kind?.stays === undefined ? [] : [kind.stays]),
    ...(isNarrow
      ? ["Make the window wider to see and arrange the panes."]
      : []),
  ];
  return (
    <Menu
      at={at}
      label={`${fullName(facts)}, more`}
      title={
        <>
          <KindIcon kind={tab.kind} named />
          <bdi>{fullName(facts)}</bdi>
        </>
      }
      groups={groups}
      note={notes.length > 0 ? notes.join(" ") : undefined}
      close={close}
    />
  );
}

/** Every open tab, by the pane that it is in. */
export function TabList({
  at,
  layout,
  draw,
  current,
  start,
  go,
  close,
}: {
  at: Anchor;
  layout: LayoutNode;
  draw: (tab: LayoutTab) => DrawnTab;
  current: string | undefined;
  start: string | undefined;
  go: (tab: LayoutTab) => void;
  close: () => void;
}) {
  const stacks = stacksOf(layout);
  return (
    <Menu
      at={at}
      label="All open tabs"
      start={start ?? current}
      close={close}
      groups={stacks.map(({ tabs }, index) => ({
        ...(stacks.length > 1 ? { title: `Pane ${index + 1}` } : {}),
        items: tabs.map((tab): MenuItem => {
          const { facts, mark } = draw(tab);
          const state = stateWords(facts, mark);
          return {
            id: tab.id,
            name: spokenEntry(tab.kind, facts, mark),
            shown: <bdi>{fullName(facts)}</bdi>,
            aside: state,
            icon: (
              <>
                <KindIcon kind={tab.kind} />
                <StateMark mark={mark} works={facts.works} />
              </>
            ),
            isCurrent: tab.id === current,
            run: () => go(tab),
          };
        }),
      }))}
    />
  );
}
