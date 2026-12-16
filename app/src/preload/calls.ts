// What each method takes and gives. The names come from the engine; which type
// belongs to which is in docs/PROTOCOL.md.

import type {
  Agent,
  AgentDetails,
  ById,
  ChatChannel,
  CreateAgent,
  CreateChannel,
  CreateProject,
  CreateSession,
  Empty,
  ListAll,
  ListProjects,
  ListSessions,
  Method,
  Page,
  Profile,
  Project,
  ProjectPurge,
  RenameProject,
  RenameSession,
  SecretDeleted,
  SecretExists,
  SecretName,
  Session,
  SetChannelAgents,
  SetSecret,
  TextPurge,
  UpdateAgent,
  UpdateProfile,
  Versioned,
} from "@goober/protocol";

interface Call<Params, Result> {
  params: Params;
  result: Result;
}

/** Add a method here when the app first needs it. */
export interface Calls {
  "engine.ping": Call<Empty, Empty>;
  "profile.get": Call<Empty, Versioned<Profile>>;
  "profile.update": Call<UpdateProfile, Versioned<Profile>>;
  "profile.purge_about": Call<Empty, Versioned<TextPurge>>;
  "agent.create": Call<CreateAgent, Versioned<AgentDetails>>;
  "agent.update": Call<UpdateAgent, Versioned<AgentDetails>>;
  "agent.get": Call<ById, Versioned<AgentDetails>>;
  "agent.archive": Call<ById, Versioned<AgentDetails>>;
  "agent.restore": Call<ById, Versioned<AgentDetails>>;
  "agent.purge_persona": Call<ById, Versioned<TextPurge>>;
  "agent.list": Call<ListAll, Page<Agent>>;
  "channel.create": Call<CreateChannel, Versioned<ChatChannel>>;
  "channel.set_agents": Call<SetChannelAgents, Versioned<ChatChannel>>;
  "channel.get": Call<ById, Versioned<ChatChannel>>;
  "channel.list": Call<ListAll, Page<ChatChannel>>;
  "project.create": Call<CreateProject, Versioned<Project>>;
  "project.rename": Call<RenameProject, Versioned<Project>>;
  "project.get": Call<ById, Versioned<Project>>;
  "project.close": Call<ById, Versioned<Project>>;
  "project.reopen": Call<ById, Versioned<Project>>;
  "project.list": Call<ListProjects, Page<Project>>;
  "project.purge": Call<ById, Versioned<ProjectPurge>>;
  "session.create": Call<CreateSession, Versioned<Session>>;
  "session.rename": Call<RenameSession, Versioned<Session>>;
  "session.get": Call<ById, Versioned<Session>>;
  "session.close": Call<ById, Versioned<Session>>;
  "session.archive": Call<ById, Versioned<Session>>;
  "session.reopen": Call<ById, Versioned<Session>>;
  "session.list": Call<ListSessions, Page<Session>>;
  "secrets.set": Call<SetSecret, Empty>;
  "secrets.exists": Call<SecretName, SecretExists>;
  "secrets.delete": Call<SecretName, SecretDeleted>;
}

/** What can be called by name: those above that the engine really has. */
export type KnownMethod = Extract<keyof Calls, Method>;
