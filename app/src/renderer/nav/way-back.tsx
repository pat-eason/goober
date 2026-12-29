// Somebody who is sent away to get something first has a way back. The address of
// where they came from follows the one that they are sent to, as with the limits:
// `#/agents/new/projects/channel/<id>` makes an agent for that channel. It has
// ids and the names of screens in it, and nothing else.

import type { Project } from "@goober/protocol";
import { outbox } from "../chat/data/talk.ts";
import { offeredProjects, usualProject } from "../home/choices.ts";
import { NEW } from "../home/new-session.ts";
import { plainName, plainSession } from "../identifiers/names.tsx";
import { draftOfNew } from "../session/begin.ts";
import { ForWork } from "../setup/for-work.tsx";
import { SetupCount, WhereInSteps } from "../setup/go-on.tsx";
import { addressOf } from "../shell/routes.ts";
import { useAll } from "./data/workspace.ts";
import { AGENTS, HOME, NEW as NEW_IN, PROJECTS, placeOf } from "./places.ts";

/** What an agent joins who is made for the place that the user came from. */
export interface Joins {
  what: "channel" | "project" | "session" | "new channel";
  id: string;
  /** For a sentence. */
  name: string;
}

export interface WayBack {
  href: string;
  /** What is there, for "Back to". */
  name: string;
  joins: Joins | undefined;
}

/** Undefined when nobody was sent, or from somewhere that is gone by now. */
export function useWayBack(from: readonly string[]): WayBack | undefined {
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  // It can't change while the box that it is written in is not on the screen.
  const waits = outbox.draft(NEW).trim() !== "";
  const [screen, kind, id = ""] = from;
  if (screen === undefined) return undefined;
  const href = addressOf(screen, ...from.slice(1));

  const channelOf = (project: Project | undefined): Joins | undefined => {
    const channel = channels.get(project?.channel_id ?? "");
    if (channel === undefined || channel.archived) return undefined;
    return { what: "channel", id: channel.id, name: plainName(channel.name) };
  };
  const usual = () =>
    usualProject(offeredProjects(projects, channels, undefined), sessions);

  if (screen === HOME)
    return {
      href,
      // Whoever sets up a proxy comes from the first step, and goes on there.
      name:
        kind === "models"
          ? "where models come from"
          : waits
            ? "your message"
            : "Home",
      joins: channelOf(usual()),
    };
  if (screen === AGENTS) {
    const agent = agents.get(kind ?? "");
    if (agent) return { href, name: plainName(agent.name), joins: undefined };
    return kind === "new"
      ? { href, name: "the new agent", joins: undefined }
      : undefined;
  }
  if (screen !== PROJECTS) return undefined;
  if (kind === "new-session")
    return {
      href,
      name: waits ? "your message" : "New session",
      joins: channelOf(projects.get(id) ?? usual()),
    };
  if (kind === "new-channel") {
    const name = "New channel";
    return { href, name, joins: { what: "new channel", id: "", name } };
  }
  const channel = kind === "channel" ? channels.get(id) : undefined;
  if (channel) {
    const name = plainName(channel.name);
    return { href, name, joins: { what: "channel", id, name } };
  }
  const project = kind === "project" ? projects.get(id) : undefined;
  if (project) {
    const name = plainName(project.name);
    const joins = { what: "project", id, name } as const;
    // One that is still to begin there. What was written is in it.
    if (from[3] !== NEW_IN) return { href, name, joins };
    const isWritten = outbox.draft(draftOfNew(id)).trim() !== "";
    return { href, name: isWritten ? "your message" : "New session", joins };
  }
  const session = kind === "session" ? sessions.get(id) : undefined;
  if (session) {
    const name = plainSession(session, "the session");
    return { href, name, joins: { what: "session", id, name } };
  }
  return undefined;
}

/** Above the heading of a page that somebody was sent to. */
export function BackLink({
  way,
  onClick,
}: {
  way: WayBack | undefined;
  onClick?: () => void;
}) {
  if (way === undefined) return null;
  return (
    <p className="way-back-line">
      <a className="way-back" href={way.href} onClick={onClick}>
        Back to {way.name}
        {way.name === "Home" && <SetupCount />}
      </a>
      {way.href === placeOf.home && <WhereInSteps />}
      {way.href.startsWith(placeOf.home) && <ForWork />}
    </p>
  );
}
