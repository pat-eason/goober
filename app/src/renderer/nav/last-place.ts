// The app opens where the user was last. What is kept of that is a screen, or
// what kind of thing it was and its id. It is never what something is called.

import { addressOf, parseRoute, type Route } from "../shell/routes.ts";
import {
  known,
  setSetting,
  type Things,
  watchKnown,
} from "./data/workspace.ts";
import { AGENTS, HOME, PROJECTS, placeOf } from "./places.ts";

const KEY = "ui.last_place";
const SETTINGS = "settings";

/** The user goes past many places on the way to one. */
const SETTLED_MS = 500;
/** So long the window waits for where it opens, or Home would flash up first. */
const HOLD_MS = 200;

/**
 * How a place is kept. Undefined for what nobody comes back to: a form that was
 * not finished, for example. Then the place before it stays the last one.
 */
export function placeToKeep({ screen, rest }: Route): string | undefined {
  const [kind = "", id] = rest;
  // Without an address the app shows its first screen.
  if (screen === "" || screen === HOME) return HOME;
  if (screen === SETTINGS) return SETTINGS;
  if (screen === AGENTS) {
    if (kind === "") return AGENTS;
    return kind === "new" ? undefined : `agent/${kind}`;
  }
  if (screen !== PROJECTS) return undefined;
  if (kind === "") return PROJECTS;
  return id && ["channel", "project", "session"].includes(kind)
    ? `${kind}/${id}`
    : undefined;
}

/** Undefined when it is gone or in the Trash. */
export function addressOfKept(
  place: string,
  {
    agents,
    channels,
    projects,
    sessions,
  }: Pick<Things, "agents" | "channels" | "projects" | "sessions">,
): string | undefined {
  const [what = HOME, id] = place.split("/");
  if (id === undefined) return addressOf(what);
  const isThere = (project: string | undefined) => {
    const it = projects.get(project ?? "");
    return it && it.name !== "purged" && it.workspace.state !== "trashed";
  };
  const channel = channels.get(id);
  switch (what) {
    case "agent":
      return agents.has(id) ? placeOf.agent(id) : undefined;
    case "channel":
      return channel && channel.name !== "purged"
        ? placeOf.channel(id)
        : undefined;
    case "project":
      return isThere(id) ? placeOf.project(id) : undefined;
    case "session":
      return isThere(sessions.get(id)?.project_id)
        ? placeOf.session(id)
        : undefined;
    default:
      return undefined;
  }
}

const isReady = () => known().phase === "ready";

const ready = () =>
  new Promise<void>((done) => {
    if (isReady()) return done();
    const stop = watchKnown(() => {
      if (!isReady()) return;
      stop();
      done();
    });
  });

function keep(): void {
  if (!isReady()) return;
  const place = placeToKeep(parseRoute(location.hash));
  const kept = known().things.settings.get(KEY) ?? HOME;
  if (place === undefined || place === kept) return;
  // Nobody asked for this, so nobody is told when it didn't work.
  setSetting(KEY, place).catch(() => {});
}

/**
 * Go to the last place and keep it from then on. Called once, before anything is
 * drawn, and done as soon as that can begin.
 */
export async function beginAtLastPlace(): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const later = () => {
    clearTimeout(timer);
    timer = setTimeout(keep, SETTLED_MS);
  };
  // Whoever has begun to do something is not taken away from it.
  let begun = location.hash !== "";
  const begin = () => {
    begun = true;
  };
  const acts = ["hashchange", "keydown", "pointerdown"];
  for (const act of acts) window.addEventListener(act, begin, true);
  const opened = ready().then(() => {
    for (const act of acts) window.removeEventListener(act, begin, true);
    const { things } = known();
    const place = things.settings.get(KEY);
    const address =
      typeof place === "string" && place !== HOME && !begun
        ? addressOfKept(place, things)
        : undefined;
    // Going back must not lead to a page without an address.
    if (address !== undefined) location.replace(address);
    window.addEventListener("hashchange", later);
    later();
  });
  const held = new Promise((done) => setTimeout(done, HOLD_MS));
  await Promise.race([opened, held]);
}
