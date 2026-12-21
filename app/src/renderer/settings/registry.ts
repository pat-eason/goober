// Everything that can be set, for the settings themselves and for search. The
// engine has a list of its own, which says what a value can be and who may
// change it. registry.test.tsx compares the two.
//
// To add a section, describe it in a file of its own and name it here.

import { appearance } from "../appearance/settings.tsx";
import { go } from "../shell/routes.ts";
import { workspaces } from "../workspaces/settings.tsx";
import { keys } from "./keys.tsx";
import { limits } from "./limits.tsx";
import { links } from "./links.tsx";
import { notifications } from "./notifications.tsx";
import { profile } from "./profile.tsx";
import type { Control, Section } from "./section.ts";
import { tools } from "./tools.tsx";

/** In the order of the list. The first one is where the settings open. */
export const SECTIONS: readonly [Section, ...Section[]] = [
  profile,
  appearance,
  notifications,
  keys,
  limits,
  tools,
  workspaces,
  links,
];

/** Has an `apply` of its own. Everything else is opened by it. */
type Direct = { kind: "switch" | "action" };

/** A setting as search needs it. */
export type Setting = { section: string } & (
  | Extract<Control, Direct>
  | (Exclude<Control, Direct> & { apply: () => void })
);

export const SETTINGS_REGISTRY: readonly Setting[] = SECTIONS.flatMap(
  ({ id: section, controls }) =>
    controls.map((control) =>
      control.kind === "switch" || control.kind === "action"
        ? { ...control, section }
        : {
            ...control,
            section,
            apply: () => go("settings", section, control.id),
          },
    ),
);

/**
 * Settings of the engine that have no control yet, and the part of the app that
 * brings it. A name with a dot at the end stands for all that begin with it.
 * Take a key out when its control comes.
 */
export const WITHOUT_CONTROL: Readonly<Record<string, string>> = {
  "look.home_scene": "the picture on the home screen",
  "look.home_animate": "the picture on the home screen",
  "tools.claude.path": "starting coding sessions",
  "tools.codex.path": "starting coding sessions",
  "assistant.": "the assistant",
  "mcp.enabled": "connecting other tools",
  "providers.chatgpt.enabled": "agents on a ChatGPT plan",
  "onboarding.": "the first run",
};
