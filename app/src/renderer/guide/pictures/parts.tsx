// What the pictures are made of. Each looks like its original in the app and is only
// drawn: it knows no project, asks for nothing and does nothing.

import type { TabKind } from "@goober/protocol";
import type { ReactNode } from "react";
import {
  Avatar,
  ChannelMark,
  OwnAvatar,
  ProjectMark,
} from "../../identifiers/marks.tsx";
import { KindIcon } from "../../workarea/kinds/icon.tsx";
import type { Somebody } from "../example.ts";
import { type Being, beingAt } from "./play.ts";

/** What the picture is at, and from when until when this part of it matters. */
export interface Timed {
  at: number | undefined;
  from: number;
  until?: number;
}

/**
 * A part that comes and steps back again. It has its room from the beginning, so
 * nothing else moves because of it.
 */
export function Part({
  at,
  from,
  until,
  look,
  children,
}: Timed & { look?: string; children: ReactNode }) {
  return (
    <div
      className={look ? `part ${look}` : "part"}
      data-is={beingAt(at, from, until)}
    >
      {children}
    </div>
  );
}

/** One thing in the place of another. Still, it is the second one. */
export function Then({
  at,
  from,
  first,
  second,
}: {
  at: number | undefined;
  /** When the second one comes. */
  from: number;
  first: ReactNode;
  second: ReactNode;
}) {
  const isSecond = at === undefined || at >= from;
  return (
    <span className="then">
      <span data-is={isSecond ? "gone" : "there"}>{first}</span>
      <span data-is={isSecond ? "there" : "gone"}>{second}</span>
    </span>
  );
}

/** A piece of the work area with its tab. */
export function Pane({
  kind,
  title,
  being = "lit",
  children,
}: {
  kind: TabKind;
  title: string;
  being?: Being;
  children: ReactNode;
}) {
  return (
    <div className="pane">
      <p className="pane-tab part" data-is={being}>
        <KindIcon kind={kind} />
        <span>{title}</span>
      </p>
      <div className="pane-inside">{children}</div>
    </div>
  );
}

/** Something that was said. Without anybody it was the user. */
export const Said = ({
  by,
  children,
}: {
  by?: Somebody;
  children: ReactNode;
}) => (
  <div className="said">
    {by ? <Avatar name={by.name} place={by.place} /> : <OwnAvatar name="" />}
    <div>
      <p className="said-by">
        {by?.name ?? "You"}
        {by && <span className="said-kind">Agent</span>}
      </p>
      {children}
    </div>
  </div>
);

/** A channel or a project with its mark. */
export const Marked = ({
  as,
  of,
}: {
  as: "channel" | "project";
  of: Parameters<typeof ChannelMark>[0] & { name: string };
}) => (
  <span className="marked-name" data-as={as}>
    {as === "channel" ? <ChannelMark {...of} /> : <ProjectMark {...of} />}
    <span>{of.name}</span>
  </span>
);

/** Words that a program prints, or that are in a file. */
export const Print = ({ children }: { children: ReactNode }) => (
  <div className="print code">{children}</div>
);

/** A button as it is drawn. `main` is the one that goes on. */
export const Drawn = ({
  weight = "second",
  children,
}: {
  weight?: "main" | "second";
  children: ReactNode;
}) => (
  <span className="drawn" data-weight={weight}>
    {children}
  </span>
);
