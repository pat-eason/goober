// This file was generated from goober-engine --print-protocol. Do not edit it.

/** Every method of the engine that the app may call. */
export const METHODS = [
  "agent.archive",
  "agent.create",
  "agent.get",
  "agent.list",
  "agent.update",
  "channel.create",
  "channel.get",
  "channel.list",
  "channel.set_agents",
  "engine.ping",
  "events.subscribe",
  "events.unsubscribe",
  "profile.get",
  "profile.update",
  "project.close",
  "project.create",
  "project.get",
  "project.list",
  "project.purge",
  "project.rename",
  "secrets.exists",
  "secrets.set",
  "session.archive",
  "session.close",
  "session.create",
  "session.get",
  "session.list",
  "session.rename",
] as const;

export type Method = (typeof METHODS)[number];
