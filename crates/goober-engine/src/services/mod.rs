//! What the engine can do. Each service is one file here and one line below.

use std::path::Path;
use std::sync::Arc;

use crate::bound::Previews;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;
use crate::{Secrets, TrashCan};

use agents::Agents;
use changes::Changes;
use chat::Chat;
use chatgpt_tokens::ChatGptTokens;
use decisions::Decisions;
use editors::Editors;
use files::Files;
use handoff::Handoffs;
use inbox::Inbox;
use plan_documents::PlanDocuments;
use pr_status::PrStatuses;
use project_workspace::ProjectWorkspaces;
use project_workspace_removal::Removal;
use providers_litellm::LiteLlmSettings;
use review::Reviews;
use search::Search;
use settings::Settings;
use tasks::Tasks;
use terminal::Terminals;
use thread_merge::ThreadMerges;
use threads::Threads;
use waiting::Clock;
use work_layout::WorkLayouts;
use work_overview::WorkOverviews;
use workspace::Workspace;

pub mod agents;
pub mod changes;
pub mod chat;
mod chatgpt_auth;
pub mod chatgpt_tokens;
pub mod decisions;
pub mod editors;
mod engine;
mod events;
pub mod files;
pub mod handoff;
pub mod inbox;
pub mod models;
pub mod plan_documents;
pub mod pr_status;
pub mod project_workspace;
pub mod project_workspace_removal;
pub mod project_workspace_runner;
mod providers_chatgpt;
pub mod providers_litellm;
pub mod review;
pub mod search;
pub mod settings;
pub mod tasks;
pub mod terminal;
pub mod thread_merge;
mod thread_restore;
pub mod threads;
mod unsent;
mod waiting;
pub mod work_layout;
pub mod work_overview;
pub mod workspace;

/// What services are made of.
#[derive(Clone)]
pub struct Context {
    pub database: Database,
    pub subscriptions: Subscriptions,
    /// What the user is being shown before it is done. One for all services.
    pub previews: Previews,
    pub secrets: Secrets,
    pub terminals: Terminals,
    pub agents: Agents,
    pub workspace: Workspace,
    pub chat: Chat,
    pub decisions: Decisions,
    pub chatgpt: ChatGptTokens,
    pub search: Search,
    pub files: Files,
    pub editors: Editors,
    pub changes: Changes,
    pub project_workspaces: ProjectWorkspaces,
    pub removal: Removal,
    pub settings: Settings,
    pub litellm: LiteLlmSettings,
    pub tasks: Tasks,
    pub handoffs: Handoffs,
    pub threads: Threads,
    pub thread_merges: ThreadMerges,
    pub work_layouts: WorkLayouts,
    pub inbox: Inbox,
    pub plan_documents: PlanDocuments,
    pub pr_statuses: PrStatuses,
    pub reviews: Reviews,
    pub work_overviews: WorkOverviews,
}

impl Context {
    pub(crate) fn new(
        database: Database,
        secrets: Secrets,
        trash: TrashCan,
        data_dir: &Path,
    ) -> Self {
        let subscriptions = Subscriptions::new(database.clone());
        let workspace = Workspace::new(database.clone(), data_dir);
        let chatgpt = ChatGptTokens::new(database.clone(), secrets.clone());
        let chat = Chat::new(
            database.clone(),
            subscriptions.clone(),
            secrets.clone(),
            chatgpt.clone(),
            data_dir,
        );
        let threads = Threads::new(database.clone());
        let project_workspaces = ProjectWorkspaces::new(database.clone(), data_dir);
        let previews = Previews::default();
        let terminals = Terminals::new(database.clone(), subscriptions.clone(), data_dir);
        let plan_documents = PlanDocuments::new(database.clone());
        let search = Search::new(
            database.clone(),
            workspace.clone(),
            chat.clone(),
            threads.clone(),
            plan_documents.clone(),
        );
        let changes = Changes::new(database.clone(), project_workspaces.clone(), search.clone());
        let files = Files::new(database.clone(), subscriptions.clone());
        files.provide_ignored(Arc::new(changes.clone()));
        chat.provide_ignored(Arc::new(changes.clone()));
        let agents = Agents::new(
            database.clone(),
            terminals.clone(),
            subscriptions.clone(),
            data_dir,
        );
        // One for both, so that nothing is put off here and waits there.
        let clock = Clock::default();
        let work_layouts = WorkLayouts::new(
            database.clone(),
            subscriptions.clone(),
            agents.clone(),
            files.clone(),
            changes.clone(),
            clock.clone(),
        );
        let decisions = Decisions::new(database.clone(), chat.clone());
        let inbox = Inbox::new(
            database.clone(),
            subscriptions.clone(),
            agents.clone(),
            chat.clone(),
            decisions.clone(),
            project_workspaces.clone(),
            clock,
        );
        let pr_statuses = PrStatuses::new(
            database.clone(),
            subscriptions.clone(),
            project_workspaces.clone(),
            changes.clone(),
            data_dir,
        );
        let work_overviews = WorkOverviews::new(
            database.clone(),
            subscriptions.clone(),
            changes.clone(),
            pr_statuses.clone(),
        );
        let tasks = Tasks::new(database.clone(), chat.clone(), previews.clone());
        let reviews = Reviews::new(
            database.clone(),
            files.clone(),
            changes.clone(),
            previews.clone(),
            agents.clone(),
            chat.clone(),
        );
        let handoffs = Handoffs::new(
            database.clone(),
            previews.clone(),
            agents.clone(),
            tasks.clone(),
            changes.clone(),
            project_workspaces.clone(),
            chat.clone(),
            subscriptions.clone(),
            reviews.clone(),
        );
        Self {
            reviews,
            work_overviews,
            pr_statuses,
            decisions,
            agents,
            work_layouts,
            inbox,
            terminals,
            search,
            workspace,
            threads,
            thread_merges: ThreadMerges::new(database.clone(), chat.clone()),
            tasks,
            handoffs,
            previews,
            plan_documents,
            litellm: LiteLlmSettings::new(database.clone(), secrets.clone(), chat.clone()),
            chatgpt,
            chat,
            editors: Editors::new(files.clone(), data_dir),
            files,
            changes,
            removal: Removal::new(project_workspaces.clone(), trash),
            project_workspaces,
            settings: Settings::new(database.clone()),
            subscriptions,
            database,
            secrets,
        }
    }
}

/// Every service of the engine.
pub(crate) fn all(context: &Context) -> Registry {
    let mut registry = Registry::default();
    engine::register(&mut registry);
    events::register(&mut registry, &context.subscriptions);
    workspace::register(&mut registry, context);
    chat::register(&mut registry, &context.chat);
    chatgpt_auth::register(&mut registry, context);
    chatgpt_tokens::register(&mut registry, context);
    search::register(&mut registry, context);
    threads::register(&mut registry, &context.threads);
    thread_merge::register(&mut registry, &context.thread_merges);
    thread_restore::register(&mut registry, &context.database);
    tasks::register(&mut registry, &context.tasks);
    decisions::register(&mut registry, &context.decisions);
    plan_documents::register(&mut registry, &context.plan_documents);
    terminal::register(&mut registry, context);
    agents::register(&mut registry, &context.agents);
    handoff::register(&mut registry, &context.handoffs);
    settings::register(&mut registry, &context.settings);
    providers_litellm::register(&mut registry, &context.litellm);
    models::register(&mut registry, &context.database, &context.chat);
    project_workspace::register(&mut registry, &context.project_workspaces);
    project_workspace_removal::register(&mut registry, &context.removal);
    files::register(&mut registry, &context.files);
    editors::register(&mut registry, &context.editors);
    changes::register(&mut registry, &context.changes);
    review::register(&mut registry, &context.reviews);
    work_layout::register(&mut registry, context);
    inbox::register(&mut registry, context);
    pr_status::register(&mut registry, &context.pr_statuses);
    work_overview::register(&mut registry, &context.work_overviews);
    unsent::register(&mut registry, &context.database);
    registry
}
