// What each method takes and gives. The names come from the engine; which type
// belongs to which is in docs/PROTOCOL.md.

import type {
  AddRepository,
  Agent,
  AgentDetails,
  Burst,
  ById,
  ChatChannel,
  ChatPurge,
  CheckCopyFiles,
  CheckWorkspaces,
  ContinueBurst,
  CopyFilesChecked,
  CreateAgent,
  CreateChannel,
  CreateProject,
  CreateSession,
  Empty,
  ForkThread,
  GetSetupLog,
  ListAll,
  ListMessages,
  ListProjects,
  ListSessions,
  ListTerminals,
  ListThreads,
  Message,
  MessagePage,
  Method,
  ModelName,
  ModelPrice,
  Page,
  Profile,
  Project,
  ProjectPurge,
  ProviderTest,
  RecoverWorkspace,
  RemoveWorkspace,
  RenameProject,
  RenameSession,
  Repository,
  RepositoryDetails,
  RepositoryRefs,
  ResizeTerminal,
  RetrySetup,
  SecretDeleted,
  SecretExists,
  SecretName,
  SendMessage,
  Session,
  SetChannelAgents,
  SetLimits,
  SetPrice,
  SetSecret,
  SetSetup,
  SetupLog,
  SetupSaved,
  SetWorkspacesRoot,
  SpawnTerminal,
  SpendLimits,
  Terminal,
  TerminalInput,
  TextPurge,
  Thread,
  UpdateAgent,
  UpdateProfile,
  UpdateRepository,
  UsageSession,
  UsageToday,
  Versioned,
  WorkspaceForgotten,
  WorkspaceRecovery,
  WorkspaceRemoval,
  WorkspaceReport,
  WorkspacesChecked,
  WorkspacesRoot,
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
  "session.send_message": Call<SendMessage, Versioned<Message>>;
  "session.send_waiting": Call<ById, Empty>;
  "session.purge": Call<ById, Versioned<ChatPurge>>;
  "message.list": Call<ListMessages, MessagePage>;
  "message.get": Call<ById, Versioned<Message>>;
  "message.purge": Call<ById, Versioned<ChatPurge>>;
  "burst.get": Call<ById, Versioned<Burst>>;
  "burst.stop": Call<ById, Versioned<Burst>>;
  "burst.continue": Call<ContinueBurst, Versioned<Burst>>;
  "thread.fork": Call<ForkThread, Versioned<Thread>>;
  "thread.get": Call<ById, Versioned<Thread>>;
  "thread.list": Call<ListThreads, Page<Thread>>;
  "thread.list_open": Call<ListThreads, Page<Thread>>;
  "thread.park": Call<ById, Versioned<Thread>>;
  "thread.reopen": Call<ById, Versioned<Thread>>;
  "limits.get": Call<Empty, SpendLimits>;
  "limits.set": Call<SetLimits, SpendLimits>;
  "price.get": Call<ModelName, ModelPrice>;
  "price.set": Call<SetPrice, ModelPrice>;
  "usage.today": Call<Empty, UsageToday>;
  "usage.session": Call<ById, UsageSession>;
  "provider.test": Call<ModelName, ProviderTest>;
  // What a terminal shows comes over a port: see `GooberApi.terminalPort`.
  "terminal.spawn": Call<SpawnTerminal, Versioned<Terminal>>;
  "terminal.get": Call<ById, Versioned<Terminal>>;
  "terminal.list": Call<ListTerminals, Page<Terminal>>;
  "terminal.input": Call<TerminalInput, Empty>;
  "terminal.resize": Call<ResizeTerminal, Empty>;
  "terminal.kill": Call<ById, Versioned<Terminal>>;
  "terminal.close": Call<ById, Empty>;
  "repository.add": Call<AddRepository, Versioned<RepositoryDetails>>;
  "repository.get": Call<ById, Versioned<RepositoryDetails>>;
  "repository.list": Call<ListAll, Page<Repository>>;
  "repository.update": Call<UpdateRepository, Versioned<RepositoryDetails>>;
  "repository.refs": Call<ById, RepositoryRefs>;
  "repository.check_copy_files": Call<CheckCopyFiles, CopyFilesChecked>;
  "repository.set_setup": Call<SetSetup, Versioned<SetupSaved>>;
  "repository.remove": Call<ById, Versioned<TextPurge>>;
  // The id is that of a workspace, not of its project.
  "workspace.setup_log": Call<GetSetupLog, SetupLog>;
  "workspace.setup_cancel": Call<ById, Empty>;
  "workspace.setup_retry": Call<RetrySetup, Empty>;
  "workspace.check": Call<CheckWorkspaces, WorkspacesChecked>;
  "workspace.root": Call<Empty, WorkspacesRoot>;
  "workspace.set_root": Call<SetWorkspacesRoot, WorkspacesRoot>;
  // A user has to see the report before anything goes to the Trash.
  "workspace.report": Call<ById, WorkspaceReport>;
  "workspace.remove": Call<RemoveWorkspace, WorkspaceRemoval>;
  "workspace.recover": Call<RecoverWorkspace, WorkspaceRecovery>;
  "workspace.restore_from_trash": Call<ById, WorkspaceRecovery>;
  "workspace.forget": Call<ById, WorkspaceForgotten>;
  "workspace.delete_merged_branch": Call<ById, Empty>;
  // The id is that of a build worktree.
  "worktree.report": Call<ById, WorkspaceReport>;
  "worktree.remove": Call<RemoveWorkspace, WorkspaceRemoval>;
}

/** What can be called by name: those above that the engine really has. */
export type KnownMethod = Extract<keyof Calls, Method>;
