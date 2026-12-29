// What the user can do on this screen besides sending something, for the list behind
// a slash. There is nothing in it that has no button or key here already: a command
// presses the button, or does what the key does. So it is there only while that is,
// and is called the same.
//
// A button is in it once it has `data-slash` with one of the names below. Those in
// the same tab as the field count, because two conversations can be side by side.

import type { ReactNode } from "react";
import { allParts } from "../../drawer/parts.ts";
import { drawerBeside } from "../../drawer/wanted.ts";
import { FIND } from "../../drawer/words.ts";
import { findable } from "../../find/places.ts";
import { FIND_HERE } from "../../find/words.ts";
import { SettingsIcon } from "../../nav/icons.tsx";
import { renameInRow } from "../../nav/row-menu.tsx";
import { SearchIcon } from "../../search/icons.tsx";
import { PlusIcon } from "../../settings/parts/parts.tsx";
import { PencilIcon, StoppedIcon } from "../../shell/icons.tsx";
import { PLAN } from "../../tasks/words.ts";
import { BranchIcon } from "../../threads/names.tsx";
import { useLooks } from "../../tools/found.ts";
import { TOOL_NAMES } from "../../tools/names.ts";
import { useUsualTool } from "../../tools/usual.ts";
import { wayTo } from "../../workarea/keyboard.ts";
import { type Action, signsOf } from "../../workarea/keys.ts";
import { KindIcon } from "../../workarea/kinds/icon.tsx";
import { installed } from "../../workspaces/then-open.tsx";

export interface Command {
  id: string;
  /** As on its button. */
  name: string;
  icon: ReactNode;
  /** As macOS writes it, such as "⌘T". */
  keys?: string | undefined;
  run: () => void;
}

interface OnScreen {
  icon: ReactNode;
  /** Where the button says something else, such as how many there are. */
  name?: string;
  keys?: string;
}

/** The buttons, in the order in which they are offered. */
const buttons = (): Record<string, OnScreen> => ({
  stop: { icon: <StoppedIcon />, keys: "\u{2318}." },
  thread: { icon: <BranchIcon /> },
  plan: { icon: <KindIcon kind="plan" />, name: PLAN },
  handoff: { icon: <KindIcon kind="coding_run" /> },
  agent: { icon: <PlusIcon /> },
  "bring-back": { icon: <BranchIcon /> },
  park: { icon: <BranchIcon /> },
  "let-go": { icon: <BranchIcon /> },
  "rename-thread": { icon: <PencilIcon /> },
  threads: { icon: <BranchIcon />, name: "Threads" },
  settings: { icon: <SettingsIcon /> },
});

const canBePressed = (it: HTMLElement): boolean =>
  it.checkVisibility() &&
  !it.matches(':disabled, [aria-disabled="true"], [data-empty]');

function onButtons(here: Element): Command[] {
  return Object.entries(buttons()).flatMap(([id, { icon, name, keys }]) => {
    const all = here.querySelectorAll<HTMLElement>(`[data-slash="${id}"]`);
    const it = [...all].find(canBePressed);
    if (it === undefined) return [];
    const said = it.getAttribute("aria-label") ?? it.textContent.trim();
    return [{ id, name: name ?? said, icon, keys, run: () => it.click() }];
  });
}

/** What a key does, if somebody listens for it. */
function onKey(id: Action, name: string, icon: ReactNode): Command[] {
  const run = wayTo(id);
  return run ? [{ id, name, icon, keys: signsOf(id), run }] : [];
}

/**
 * Asked for each time that the list is drawn, so it is what can be done right then.
 * `session` is undefined where the field belongs to none yet.
 */
export function useCommands(
  project: string | undefined,
  session: string | undefined,
): (field: HTMLElement | null) => Command[] {
  const tool = useUsualTool(project);
  const isInstalled = installed(useLooks()).includes(tool);
  return (field) => {
    // On the home screen there are no tabs, and what is here is about a tab.
    const here = field?.closest(".tab-panel");
    if (!here) return [];
    const find = findable();
    const show = session === undefined ? undefined : drawerBeside(session);
    const pressed = onButtons(here);
    // In a thread that word is about the thread, and it is there once.
    const isThread = pressed.some(({ id }) => id === "rename-thread");
    const rename =
      session === undefined || isThread ? undefined : renameInRow(session);
    return [
      ...pressed,
      ...onKey("new_terminal", "New terminal", <KindIcon kind="terminal" />),
      ...(isInstalled
        ? onKey(
            "new_run",
            `Start ${TOOL_NAMES[tool]}`,
            <KindIcon kind="coding_run" />,
          )
        : []),
      ...(show
        ? [
            ...allParts().map(({ id, label, Icon }) => ({
              id,
              name: label,
              icon: <Icon />,
              run: () => show(id),
            })),
            ...onKey("find_in_files", FIND.name, <SearchIcon />),
          ]
        : []),
      ...(find
        ? [
            {
              id: "find",
              name: FIND_HERE.name,
              icon: <SearchIcon />,
              keys: signsOf("find"),
              run: () => find.open(),
            },
          ]
        : []),
      ...(rename
        ? [{ id: "rename", name: "Rename", icon: <PencilIcon />, run: rename }]
        : []),
    ];
  };
}
