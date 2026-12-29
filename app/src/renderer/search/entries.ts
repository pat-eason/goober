// What the app itself has to offer: every setting, every page of the settings,
// and the places and beginnings that somebody looks for by name.
//
// Return does what the row says and nothing with more to it. No entry sends
// something or deletes. One that leads to such a thing opens the place that has its
// own question. A coding tool starts from here by its name: see work.ts. What runs
// already is found by what it works on: see running.tsx.

import { SETTINGS, type SettingInfo } from "@goober/protocol";
import { type ReactNode, useMemo } from "react";
import { GUIDE_NAME, guideAt, IDEAS } from "../guide/ideas.ts";
import { toMessageBox } from "../home/start.tsx";
import { explainUndone } from "../nav/data/problems.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { useOffered } from "../providers/offered.ts";
import { SWITCHES } from "../providers/place-facts.ts";
import { toast } from "../settings/parts/messages.ts";
import { SECTIONS, SETTINGS_REGISTRY } from "../settings/registry.ts";
import { call } from "../shell/engine.ts";
import { go } from "../shell/routes.ts";
import type { Entry } from "./data/results.ts";
import { Searchable } from "./data/words.ts";
import { runningOf } from "./running.tsx";
import { workOf } from "./work.ts";

/** Where the user is, for what is made there. */
export interface Here {
  channel?: string | undefined;
  project?: string | undefined;
  session?: string | undefined;
}

export interface Own extends Entry {
  /** What Return does, on its button and at the bottom. */
  does: string;
  /** The same in a sentence, beside the list. */
  says: string;
  /** Leaves the search. */
  run: (here: Here) => void;
  /** It leads nowhere: something is different after it. */
  changes?: boolean;
  /** Turns it on or off, and the search stays. */
  flip?: (on: boolean) => Promise<void>;
  /** The control itself, for beside the list. */
  itself?: ReactNode;
  /** In place of the sign of its kind. */
  mark?: ReactNode;
  /** What it does right now, at the end of its row. */
  now?: string | undefined;
}

const words = (all: readonly string[]) => all.map((it) => new Searchable(it));

/**
 * Whether the engine says that a change is no more than it looks like. It keeps
 * the same list for the tools of an assistant. Everything else has more to it,
 * such as what somebody is told about their money, and is changed on its page,
 * where that is said.
 */
function isSmall(key: string): boolean {
  const info = (SETTINGS as Record<string, SettingInfo>)[key];
  return info?.tool_access === "right_away";
}

const sectionOf = (id: string) => SECTIONS.find((section) => section.id === id);

const settings = SETTINGS_REGISTRY.map((setting): Own => {
  const { id, label, synonyms, section } = setting;
  const own = {
    id,
    kind: "setting" as const,
    label: new Searchable(label),
    synonyms: words(synonyms),
    about: new Searchable(`Settings, ${sectionOf(section)?.label ?? ""}`),
    does: "Open in Settings",
    says: "It is changed in the settings.",
    run: () => go("settings", section, id),
    itself: setting.itself,
  };
  if (setting.kind === "switch" && isSmall(id))
    return { ...own, flip: setting.apply };
  if (setting.kind === "action")
    return {
      ...own,
      does: label,
      says: "Everything looks as it did when Goober was new. You can undo it.",
      changes: true,
      run: () => void setting.apply(),
    };
  return own;
});

const pages = SECTIONS.flatMap((section) => {
  const { id: at, label, title, lead, synonyms = [], pages = [] } = section;
  const others = title === label ? synonyms : [title, ...synonyms];
  return [
    page(at, label, others, lead, "Settings", () => go("settings", at)),
    ...pages.map(({ id, title, lead }) =>
      page(id, title, [], lead, `Settings, ${label}`, () =>
        go("settings", at, id),
      ),
    ),
  ];
});

function page(
  id: string,
  label: string,
  synonyms: readonly string[],
  says: string,
  about: string,
  run: () => void,
): Own {
  return {
    id: `page ${id}`,
    kind: "setting",
    isPage: true,
    label: new Searchable(label),
    synonyms: words(synonyms),
    about: new Searchable(about),
    does: "Open",
    says,
    run,
  };
}

const action = (
  id: string,
  label: string,
  synonyms: string[],
  says: string,
  run: Own["run"],
  does = "Open",
): Own => ({
  id,
  kind: "action",
  label: new Searchable(label),
  synonyms: words(synonyms),
  about: new Searchable(says),
  does,
  says,
  run,
});

/** Shown before anything is typed. */
export const BEGINNINGS: readonly Own[] = [
  action(
    "new-session",
    "New session",
    ["start a session", "new chat", "new conversation", "ask agents"],
    "Ask your agents something new.",
    ({ project }) => {
      if (!toMessageBox()) goTo(placeOf.newSession(project));
    },
  ),
  action(
    "new-project",
    "New project",
    [
      "create a project",
      "add a folder",
      "open a folder",
      "add a repository",
      "git",
    ],
    "A folder or a repository to work in.",
    ({ channel }) => goTo(placeOf.newProject(channel)),
  ),
  action(
    "new-channel",
    "New channel",
    ["create a channel", "add a channel"],
    "A place for projects that belong together.",
    () => goTo(placeOf.newChannel),
  ),
  action(
    "new-agent",
    "New agent",
    [
      "create an agent",
      "add an agent",
      "choose a model",
      "pick a model",
      "who answers",
      "Claude Opus",
      "Claude Sonnet",
      "GPT",
      "GLM",
    ],
    "Somebody else to ask, with a model of your choice.",
    () => goTo(placeOf.newAgent),
  ),
];

export const EVERYTHING_THAT_RUNS: Own = action(
  "terminals",
  "Terminals",
  ["shell", "command line", "console", "running", "everything that runs"],
  "Everything that runs in your projects, and the terminals in your home folder.",
  () => go("terminals"),
);

const places: readonly Own[] = [
  action(
    "home",
    "Home",
    [
      "start",
      "get started",
      "getting started",
      "first steps",
      "set up Goober",
      "setup",
      "what is left to do",
    ],
    "Begin something new, or go on where you left off.",
    () => go("home"),
  ),
  action(
    "projects",
    "All projects",
    ["overview", "all channels", "all sessions", "show archived"],
    "Every channel with its projects.",
    () => goTo(placeOf.everything),
  ),
  EVERYTHING_THAT_RUNS,
  action(
    "agents",
    "Agents",
    [
      "all agents",
      "team",
      "change the model of an agent",
      "another model",
      "personality",
    ],
    "Everybody you can ask.",
    () => go("agents"),
  ),
  action(
    "settings",
    "Settings",
    ["preferences", "options"],
    "Everything that can be set.",
    () => go("settings"),
  ),
  {
    ...action(
      "search-again",
      "Make the search index again",
      ["rebuild search", "reindex", "repair search", "search finds nothing"],
      "For when something is there and isn't found. It changes nothing else.",
      () => void makeAgain(),
      "Make it again",
    ),
    changes: true,
  },
];

/** What Goober's own words mean: all of them, and each at its place. */
const guide: readonly Own[] = [
  action(
    "guide",
    GUIDE_NAME,
    ["help", "guide", "manual", "tutorial", "learn", "introduction"],
    "What its own words mean, with one example and pictures.",
    () => goTo(guideAt()),
  ),
  ...IDEAS.map(({ id, name, asks, words, says }) => ({
    ...action(`guide-${id}`, asks, [name, ...words], says, () =>
      goTo(guideAt(id)),
    ),
    explains: true,
  })),
];

async function makeAgain(): Promise<void> {
  const text =
    "Goober is making its search index again. Until that's done, something can be missing from what is found.";
  try {
    await call("search.rebuild", {});
    toast({ text });
  } catch (error) {
    toast({ text: explainUndone("The search index stays as it is.", error) });
  }
}

export const OWN: readonly Own[] = [
  ...settings,
  ...pages,
  ...BEGINNINGS,
  ...places,
  ...guide,
];

/** Those without the row of a plan that isn't there to be set. */
export function useOwn(): readonly Own[] {
  const { claude_plan, chatgpt } = useOffered();
  return useMemo(() => {
    const hidden: string[] = [];
    if (!claude_plan) hidden.push(SWITCHES.claude_plan);
    if (!chatgpt) hidden.push(SWITCHES.chatgpt);
    return OWN.filter(({ id }) => !hidden.includes(id));
  }, [claude_plan, chatgpt]);
}

const byKey = new Map(OWN.map((own) => [`${own.kind} ${own.id}`, own]));

const [ACTION, RUNNING] = ["action ", "running "];

/** What belongs to a row of the list. */
export function ownOf({ key }: { key: string }): Own | undefined {
  const own = byKey.get(key);
  if (own !== undefined) return own;
  if (key.startsWith(ACTION)) return workOf(key.slice(ACTION.length));
  return key.startsWith(RUNNING)
    ? runningOf(key.slice(RUNNING.length))
    : undefined;
}
