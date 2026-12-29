// What each method takes and gives. The names come from the engine; which type
// belongs to which is in docs/PROTOCOL.md.

import type {
  AcceptSuggestion,
  AddDecision,
  AddFiles,
  AddRepository,
  AddReviewComment,
  AddSessionAgent,
  AddTask,
  AdoptWorkLayout,
  Agent,
  AgentDetails,
  AgentFiles,
  AllowedSite,
  AnswerDecision,
  AnswerInboxItem,
  AskUsedUp,
  Burst,
  ById,
  ChangeDecision,
  ChangeList,
  ChannelPurge,
  ChatChannel,
  ChatGptPlanEnabled,
  ChatPurge,
  CheckAddress,
  CheckCodingTool,
  CheckCopyFiles,
  CheckPalette,
  CheckTasks,
  CheckWorkspaces,
  ClaudePlanEnabled,
  ClaudePlanState,
  ClaudePlanUsedUp,
  ClosedTerminal,
  CloseTerminal,
  CodingRun,
  CodingToolChecked,
  CodingToolHooks,
  ConfirmMerge,
  ConfirmTasks,
  ContextMeter,
  ContinueBurst,
  CopyFilesChecked,
  CountTasks,
  CreateAgent,
  CreateChannel,
  CreatePlanDocument,
  CreateProject,
  CreateSession,
  Decision,
  DecisionBlock,
  DecisionList,
  DraftHandoff,
  DraftMerge,
  EditDecision,
  EditorList,
  EditTask,
  Empty,
  FetchRepository,
  FileContent,
  FileDiff,
  FileList,
  FilesRead,
  FindProgram,
  FindPullRequest,
  ForkThread,
  FoundLines,
  GetDiff,
  GetOverview,
  GetPlanDocument,
  GetSettings,
  GetSetupLog,
  HandoffConfirmed,
  HandoffDrafted,
  HandoffDraftPrice,
  HandoffPreviewed,
  HandoffSends,
  Inbox,
  InboxNewsList,
  InPlace,
  KeepUnsent,
  LastSession,
  LayoutFile,
  LeaveOutTask,
  ListAll,
  ListChanges,
  ListChannels,
  ListCodingRuns,
  ListDecisionBlocks,
  ListDecisions,
  ListElsewhere,
  ListFiles,
  ListMessages,
  ListModels,
  ListPastDecisions,
  ListPastTasks,
  ListPlanDocuments,
  ListProjects,
  ListRecent,
  ListReview,
  ListSessions,
  ListSkills,
  ListTaskBlocks,
  ListTasks,
  ListTaskVersions,
  ListTerminals,
  ListThreads,
  ListViewed,
  LiteLlmAddress,
  LiteLlmModels,
  LiteLlmSetup,
  MarkReviewDone,
  MarkViewed,
  MeasureSkill,
  MergeDraft,
  Merged,
  MergePreview,
  Message,
  MessagePage,
  Method,
  ModelList,
  ModelName,
  ModelPrice,
  MoveDecision,
  MovePlanDocument,
  MoveProject,
  MoveTask,
  OfProject,
  OpenFileRef,
  OpenInEditor,
  Page,
  PaletteCheck,
  PlaceMarks,
  PlanDocument,
  PlanDocumentChanges,
  PlanDocumentHistory,
  PlanDocumentProposalId,
  PlanDocumentText,
  PlanDocumentVersion,
  PlanLimits,
  PreviewHandoff,
  PreviewOf,
  PreviewReview,
  PreviewTaskCheck,
  PrFolder,
  PriceHandoffDraft,
  PriceReply,
  Profile,
  ProgramElsewhere,
  ProgramPlace,
  Project,
  ProjectFolder,
  ProjectPurge,
  ProjectReading,
  ProjectToolSettings,
  ProjectToolSettingsFound,
  ProviderTest,
  PrRefreshed,
  PrStatus,
  PrStatusSwitch,
  PullRequestFound,
  PurgeSetting,
  PurgeText,
  PutOffInboxItem,
  ReadContext,
  ReadFile,
  RecentSession,
  RecoverWorkspace,
  RemoveWorkspace,
  RenamePlanDocument,
  RenameProject,
  RenameSession,
  RenameTerminal,
  RenameThread,
  ReorderTask,
  ReplyPrice,
  Repository,
  RepositoryDetails,
  RepositoryFetched,
  RepositoryRefs,
  ResetSettings,
  ResizeTerminal,
  RestoredThread,
  RestorePlanDocument,
  ResumeCodingRun,
  RetrySetup,
  ReviewComment,
  ReviewCopied,
  ReviewList,
  ReviewPreview,
  ReviewPurge,
  ReviewSend,
  ReviewSent,
  ReviewTasks,
  RunDecisions,
  RunTasks,
  SavePlanDocument,
  SearchFiles,
  SearchPreview,
  SearchQuery,
  SearchRebuild,
  SearchResults,
  SecretDeleted,
  SecretExists,
  SecretName,
  SeenPlanDocument,
  SendMessage,
  SendReview,
  SendReviewNow,
  Session,
  SessionAgentAdded,
  SetAgentPlanDocuments,
  SetAgentReading,
  SetChannelAgents,
  SetChatGptPlan,
  SetClaudePlan,
  SetCodingToolPath,
  SetDecisionsSuggest,
  SetLimits,
  SetLiteLlm,
  SetLiteLlmModels,
  SetLook,
  SetPlanLimits,
  SetPrice,
  SetProjectAgents,
  SetPrStatus,
  SetSecret,
  SetSetting,
  SetSetup,
  SetTaskDeps,
  SetTasksSuggest,
  SettingsChanged,
  SettingValues,
  SetupLog,
  SetupSaved,
  SetWorkLayout,
  SetWorkspacesRoot,
  ShowCodingToolHooks,
  ShownDecision,
  SignedOut,
  SignInCancelled,
  SignInNotice,
  SignInState,
  SkillList,
  SkillSize,
  SkillText,
  SpawnTerminal,
  SpendLimits,
  StartCodingRun,
  StartHandoff,
  StopHandoffDraft,
  TakeBackInboxItem,
  TakeProgram,
  Task,
  TaskAt,
  TaskBlock,
  TaskCheck,
  TaskCheckPreview,
  TaskCounts,
  TaskList,
  TaskReview,
  TasksConfirmed,
  TasksSuggestPrice,
  TaskVersion,
  Terminal,
  TerminalInput,
  TextPurge,
  Thread,
  UndoSetting,
  UnmarkViewed,
  UnsentKept,
  UnsentTexts,
  UpdateAgent,
  UpdateChannel,
  UpdateProfile,
  UpdateProject,
  UpdateRepository,
  UpdateReviewComment,
  UsageSession,
  UsageToday,
  Versioned,
  ViewedFiles,
  WatchFiles,
  WatchPr,
  WorkLayout,
  WorkOverview,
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
  "channel.update": Call<UpdateChannel, Versioned<ChatChannel>>;
  "channel.set_agents": Call<SetChannelAgents, Versioned<ChatChannel>>;
  "channel.set_look": Call<SetLook, Versioned<ChatChannel>>;
  "channel.get": Call<ById, Versioned<ChatChannel>>;
  "channel.archive": Call<ById, Versioned<ChatChannel>>;
  "channel.restore": Call<ById, Versioned<ChatChannel>>;
  "channel.purge": Call<ById, Versioned<ChannelPurge>>;
  "channel.list": Call<ListChannels, Page<ChatChannel>>;
  "project.create": Call<CreateProject, Versioned<Project>>;
  "project.rename": Call<RenameProject, Versioned<Project>>;
  "project.update": Call<UpdateProject, Versioned<Project>>;
  "project.set_look": Call<SetLook, Versioned<Project>>;
  "project.move": Call<MoveProject, Versioned<Project>>;
  "project.set_agents": Call<SetProjectAgents, Versioned<Project>>;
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
  "session.recent": Call<ListRecent, Versioned<RecentSession[]>>;
  "session.add_agent": Call<AddSessionAgent, Versioned<SessionAgentAdded>>;
  "secrets.set": Call<SetSecret, Empty>;
  "secrets.exists": Call<SecretName, SecretExists>;
  "secrets.delete": Call<SecretName, SecretDeleted>;
  // A sign-in starts in the main process: see `chatgptSignIn` in api.ts.
  "chatgpt.sign_in_notice": Call<Empty, SignInNotice>;
  "chatgpt.sign_in_state": Call<Empty, SignInState>;
  "chatgpt.sign_in_cancel": Call<Empty, SignInCancelled>;
  "chatgpt.sign_out": Call<Empty, SignedOut>;
  "settings.get": Call<GetSettings, Versioned<Partial<SettingValues>>>;
  "settings.set": Call<SetSetting, Versioned<SettingsChanged>>;
  "settings.reset": Call<ResetSettings, Versioned<SettingsChanged>>;
  "settings.undo": Call<UndoSetting, Versioned<SettingsChanged>>;
  "settings.purge": Call<PurgeSetting, Versioned<TextPurge>>;
  "settings.check_palette": Call<CheckPalette, PaletteCheck>;
  "links.allow_site": Call<AllowedSite, Versioned<SettingsChanged>>;
  "links.remove_site": Call<AllowedSite, Versioned<SettingsChanged>>;
  "litellm.check": Call<CheckAddress, LiteLlmAddress>;
  "litellm.get": Call<Empty, LiteLlmSetup>;
  "litellm.set": Call<SetLiteLlm, LiteLlmSetup>;
  "litellm.remove": Call<Empty, LiteLlmSetup>;
  "litellm.list_models": Call<Empty, LiteLlmModels>;
  "litellm.set_models": Call<SetLiteLlmModels, Versioned<SettingsChanged>>;
  "session.send_message": Call<SendMessage, Versioned<Message>>;
  "session.send_waiting": Call<ById, Empty>;
  "session.purge": Call<PurgeText, Versioned<ChatPurge>>;
  "message.list": Call<ListMessages, MessagePage>;
  "message.get": Call<ById, Versioned<Message>>;
  "message.purge": Call<PurgeText, Versioned<ChatPurge>>;
  "message.skill": Call<ById, SkillText>;
  "skill.list": Call<ListSkills, SkillList>;
  "skill.measure": Call<MeasureSkill, SkillSize>;
  "burst.get": Call<ById, Versioned<Burst>>;
  "burst.stop": Call<ById, Versioned<Burst>>;
  "burst.continue": Call<ContinueBurst, Versioned<Burst>>;
  "burst.answer_now": Call<ContinueBurst, Versioned<Burst>>;
  "context.meter": Call<ReadContext, Versioned<ContextMeter>>;
  "thread.fork": Call<ForkThread, Versioned<Thread>>;
  "thread.get": Call<ById, Versioned<Thread>>;
  "thread.list": Call<ListThreads, Page<Thread>>;
  "thread.list_open": Call<ListThreads, Page<Thread>>;
  "thread.rename": Call<RenameThread, Versioned<Thread>>;
  "thread.park": Call<ById, Versioned<Thread>>;
  "thread.reopen": Call<ById, Versioned<Thread>>;
  "search.add_files": Call<AddFiles, Empty>;
  "search.query": Call<SearchQuery, SearchResults>;
  "search.preview": Call<PreviewOf, Versioned<SearchPreview>>;
  "search.rebuild": Call<Empty, SearchRebuild>;
  "thread.merge.preview": Call<ById, Versioned<MergePreview>>;
  "thread.merge.draft": Call<DraftMerge, Versioned<MergeDraft>>;
  "thread.merge.confirm": Call<ConfirmMerge, Versioned<Merged>>;
  "thread.discard": Call<ById, Versioned<Thread>>;
  "thread.restore": Call<ById, Versioned<RestoredThread>>;
  "tasks.list": Call<ListTasks, Versioned<TaskList>>;
  "tasks.past": Call<ListPastTasks, Page<Task>>;
  "tasks.get": Call<ById, Versioned<Task>>;
  "tasks.versions": Call<ListTaskVersions, Page<TaskVersion>>;
  "tasks.blocks": Call<ListTaskBlocks, Page<TaskBlock>>;
  "tasks.counts": Call<CountTasks, Versioned<TaskCounts>>;
  "tasks.add": Call<AddTask, Versioned<Task>>;
  "tasks.edit": Call<EditTask, Versioned<Task>>;
  "tasks.accept": Call<AcceptSuggestion, Versioned<Task>>;
  "tasks.drop": Call<TaskAt, Versioned<Task>>;
  "tasks.restore": Call<ById, Versioned<Task>>;
  "tasks.reorder": Call<ReorderTask, Versioned<Task>>;
  "tasks.move": Call<MoveTask, Versioned<Task>>;
  "tasks.set_deps": Call<SetTaskDeps, Versioned<Task>>;
  "tasks.mark_done": Call<TaskAt, Versioned<Task>>;
  "tasks.check.preview": Call<PreviewTaskCheck, Versioned<TaskCheckPreview>>;
  "tasks.check": Call<CheckTasks, Versioned<TaskCheck>>;
  "tasks.review": Call<ReviewTasks, Versioned<TaskReview>>;
  "tasks.leave_out": Call<LeaveOutTask, Versioned<TaskReview>>;
  "tasks.confirm": Call<ConfirmTasks, Versioned<TasksConfirmed>>;
  "tasks.of_run": Call<ById, Versioned<RunTasks>>;
  "handoff.draft_price": Call<PriceHandoffDraft, Versioned<HandoffDraftPrice>>;
  // Only for a button with that amount on it. It answers when the brief is written.
  "handoff.draft": Call<DraftHandoff, Versioned<HandoffDrafted>>;
  "handoff.draft_stop": Call<StopHandoffDraft, Empty>;
  "handoff.preview": Call<PreviewHandoff, Versioned<HandoffPreviewed>>;
  // Only for a button that the user pressed below that preview.
  "handoff.confirm": Call<StartHandoff, Versioned<HandoffConfirmed>>;
  "handoff.sends": Call<ById, Versioned<HandoffSends>>;
  "decisions.list": Call<ListDecisions, Versioned<DecisionList>>;
  "decisions.blocks": Call<ListDecisionBlocks, Page<DecisionBlock>>;
  "decisions.get": Call<ById, Versioned<Decision>>;
  "decisions.past": Call<ListPastDecisions, Page<Decision>>;
  "decisions.reply_price": Call<PriceReply, Versioned<ReplyPrice>>;
  // Only for a button that the user pressed below that question.
  "decisions.answer": Call<AnswerDecision, Versioned<Decision>>;
  "decisions.add": Call<AddDecision, Versioned<Decision>>;
  "decisions.edit": Call<EditDecision, Versioned<Decision>>;
  "decisions.change": Call<ChangeDecision, Versioned<Decision>>;
  "decisions.reopen": Call<ShownDecision, Versioned<Decision>>;
  "decisions.drop": Call<ShownDecision, Versioned<Decision>>;
  "decisions.move": Call<MoveDecision, Versioned<Decision>>;
  "decisions.restore": Call<ById, Versioned<Decision>>;
  "decisions.of_run": Call<ById, Versioned<RunDecisions>>;
  "docs.list": Call<ListPlanDocuments, Page<PlanDocument>>;
  "docs.get": Call<GetPlanDocument, Versioned<PlanDocumentText>>;
  "docs.history": Call<PlanDocumentHistory, Page<PlanDocumentVersion>>;
  "docs.changes": Call<ById, Versioned<PlanDocumentChanges>>;
  "docs.create": Call<CreatePlanDocument, Versioned<PlanDocument>>;
  // Each is a version that is kept, so never with each key.
  "docs.save": Call<SavePlanDocument, Versioned<PlanDocument>>;
  "docs.rename": Call<RenamePlanDocument, Versioned<PlanDocument>>;
  "docs.restore": Call<RestorePlanDocument, Versioned<PlanDocument>>;
  "docs.take": Call<PlanDocumentProposalId, Versioned<PlanDocument>>;
  "docs.leave": Call<PlanDocumentProposalId, Versioned<PlanDocument>>;
  "docs.seen": Call<SeenPlanDocument, Versioned<PlanDocument>>;
  "docs.archive": Call<ById, Versioned<PlanDocument>>;
  "docs.unarchive": Call<ById, Versioned<PlanDocument>>;
  "docs.move": Call<MovePlanDocument, Versioned<PlanDocument>>;
  "docs.purge": Call<ById, Versioned<TextPurge>>;
  // Only for a click below the sentence that says what it means.
  "agent.set_plan_documents": Call<
    SetAgentPlanDocuments,
    Versioned<AgentDetails>
  >;
  // Only for what the user said when they saw who gets what is read.
  "project.set_agent_reading": Call<SetAgentReading, Versioned<Project>>;
  "project.agent_reading": Call<ById, Versioned<ProjectReading>>;
  "agent.file_access": Call<ById, Versioned<AgentFiles>>;
  "agent.try_files_again": Call<ById, Versioned<AgentFiles>>;
  "message.files_read": Call<ById, Versioned<FilesRead>>;
  "project.set_tasks_suggest": Call<SetTasksSuggest, Versioned<Project>>;
  "project.tasks_suggest_price": Call<ById, Versioned<TasksSuggestPrice>>;
  "project.set_decisions_suggest": Call<
    SetDecisionsSuggest,
    Versioned<Project>
  >;
  "project.decisions_suggest_price": Call<ById, Versioned<TasksSuggestPrice>>;
  "limits.get": Call<Empty, SpendLimits>;
  "limits.set": Call<SetLimits, SpendLimits>;
  "limits.get_plan": Call<Empty, PlanLimits>;
  "limits.set_plan": Call<SetPlanLimits, PlanLimits>;
  "chatgpt.set_enabled": Call<SetChatGptPlan, ChatGptPlanEnabled>;
  "claude_plan.state": Call<Empty, ClaudePlanState>;
  "claude_plan.used_up": Call<AskUsedUp, ClaudePlanUsedUp>;
  "claude_plan.set_enabled": Call<SetClaudePlan, ClaudePlanEnabled>;
  "models.list": Call<ListModels, ModelList>;
  "price.get": Call<ModelName, ModelPrice>;
  "price.set": Call<SetPrice, ModelPrice>;
  "unsent.keep": Call<KeepUnsent, UnsentKept>;
  "unsent.list": Call<Empty, UnsentTexts>;
  "usage.today": Call<Empty, UsageToday>;
  "usage.session": Call<ById, UsageSession>;
  "provider.test": Call<ModelName, ProviderTest>;
  "files.list": Call<ListFiles, FileList>;
  "files.read": Call<ReadFile, FileContent>;
  "files.search": Call<SearchFiles, FoundLines>;
  "files.watch": Call<WatchFiles, Empty>;
  "files.unwatch": Call<WatchFiles, Empty>;
  // Only for a click. It starts another app on the user's Mac.
  "editors.list": Call<Empty, EditorList>;
  "editors.open": Call<OpenInEditor, Empty>;
  "files.diff": Call<GetDiff, FileDiff>;
  // Only for what the user ticked. It is for the contents of that moment, and not
  // for what comes after them.
  "files.mark_viewed": Call<MarkViewed, Empty>;
  "files.unmark_viewed": Call<UnmarkViewed, Empty>;
  "files.viewed_list": Call<ListViewed, ViewedFiles>;
  // The comments of the user's on the lines of a file. Only for what they wrote.
  "review.list": Call<ListReview, Versioned<ReviewList>>;
  "review.add": Call<AddReviewComment, Versioned<ReviewComment>>;
  "review.update": Call<UpdateReviewComment, Versioned<ReviewComment>>;
  "review.mark_done": Call<MarkReviewDone, Versioned<ReviewComment>>;
  "review.delete": Call<ById, Versioned<ReviewPurge>>;
  // All of what would go to a coding tool. It sends nothing.
  "review.preview": Call<PreviewReview, Versioned<ReviewPreview>>;
  // Only for a button that the user pressed below that preview.
  "review.send": Call<SendReview, Versioned<ReviewSent>>;
  "review.send_now": Call<SendReviewNow, Versioned<ReviewSent>>;
  "review.cancel": Call<ById, Versioned<ReviewSend>>;
  "review.copied": Call<ReviewCopied, Versioned<ReviewSend>>;
  // What a terminal shows comes over a port: see `GooberApi.terminalPort`.
  "terminal.spawn": Call<SpawnTerminal, Versioned<Terminal>>;
  "terminal.get": Call<ById, Versioned<Terminal>>;
  "terminal.list": Call<ListTerminals, Page<Terminal>>;
  "terminal.input": Call<TerminalInput, Empty>;
  "terminal.resize": Call<ResizeTerminal, Empty>;
  "terminal.kill": Call<ById, Versioned<Terminal>>;
  "terminal.close": Call<CloseTerminal, ClosedTerminal>;
  "terminal.rename": Call<RenameTerminal, Versioned<Terminal>>;
  "coding_run.get": Call<ById, Versioned<CodingRun>>;
  "coding_run.list": Call<ListCodingRuns, Page<CodingRun>>;
  // Only for what the user does. From here neither has a text for the tool: what it
  // should do is typed into its terminal, or is handed off.
  "coding_run.start": Call<Omit<StartCodingRun, "brief">, Versioned<CodingRun>>;
  // It keeps the conversation, and is refused while anything goes on.
  "coding_run.park": Call<ById, Versioned<CodingRun>>;
  "coding_run.resume": Call<
    Omit<ResumeCodingRun, "prompt">,
    Versioned<CodingRun>
  >;
  // Whenever its terminal is in front of the user, and only then.
  "coding_run.seen": Call<ById, Empty>;
  "coding_tool.check": Call<CheckCodingTool, CodingToolChecked>;
  "coding_tool.set_path": Call<SetCodingToolPath, Empty>;
  "coding_tool.hooks": Call<ShowCodingToolHooks, CodingToolHooks>;
  "coding_tool.project_settings": Call<
    ProjectToolSettings,
    ProjectToolSettingsFound
  >;
  "inbox.items": Call<Empty, Versioned<Inbox>>;
  // Only for a button that the user pressed, or the number of a decision.
  "inbox.answer": Call<AnswerInboxItem, Versioned<Inbox>>;
  "inbox.later": Call<PutOffInboxItem, Versioned<Inbox>>;
  "inbox.unlater": Call<TakeBackInboxItem, Versioned<Inbox>>;
  "inbox.news": Call<Empty, Versioned<InboxNewsList>>;
  "work_layout.get": Call<InPlace, WorkLayout>;
  "work_layout.set": Call<SetWorkLayout, WorkLayout>;
  "work_layout.touch": Call<InPlace, Empty>;
  "work_layout.last": Call<OfProject, LastSession>;
  "work_layout.marks": Call<OfProject, PlaceMarks[]>;
  "work_layout.elsewhere": Call<ListElsewhere, ProgramElsewhere[]>;
  "work_layout.find": Call<FindProgram, ProgramPlace>;
  // For a session that the user has just begun with a message.
  "work_layout.adopt": Call<AdoptWorkLayout, WorkLayout>;
  // Only for something that the user clicked.
  "work_layout.take": Call<TakeProgram, WorkLayout>;
  "work_layout.file_ref": Call<OpenFileRef, LayoutFile>;
  "repository.add": Call<AddRepository, Versioned<RepositoryDetails>>;
  "repository.get": Call<ById, Versioned<RepositoryDetails>>;
  "repository.list": Call<ListAll, Page<Repository>>;
  "repository.update": Call<UpdateRepository, Versioned<RepositoryDetails>>;
  "repository.refs": Call<ById, RepositoryRefs>;
  "repository.fetch": Call<FetchRepository, RepositoryFetched>;
  "repository.find_pull_request": Call<FindPullRequest, PullRequestFound>;
  "repository.check_copy_files": Call<CheckCopyFiles, CopyFilesChecked>;
  "repository.set_setup": Call<SetSetup, Versioned<SetupSaved>>;
  "repository.remove": Call<ById, Versioned<TextPurge>>;
  "workspace.folders": Call<OfProject, ProjectFolder[]>;
  "workspace.changes": Call<ListChanges, ChangeList>;
  // From what was read before. The engine asks GitHub only while somebody watches,
  // and only for a project whose user has turned that on.
  "pr.status": Call<PrFolder, PrStatus>;
  "pr.watch": Call<WatchPr, Empty>;
  "pr.unwatch": Call<PrFolder, Empty>;
  // Only for a click.
  "pr.refresh": Call<PrFolder, PrRefreshed>;
  // To turn it on takes a click that the main process has seen.
  "project.set_pr_status": Call<SetPrStatus, PrStatusSwitch>;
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
  "work.overview": Call<GetOverview, WorkOverview>;
  // The id is that of a build worktree.
  "worktree.report": Call<ById, WorkspaceReport>;
  "worktree.remove": Call<RemoveWorkspace, WorkspaceRemoval>;
}

/** What can be called by name: those above that the engine really has. */
export type KnownMethod = Extract<keyof Calls, Method>;
