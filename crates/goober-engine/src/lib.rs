//! The background engine.
//!
//! It listens on a Unix socket in the data directory and serves the app, and
//! only the app. `docs/PROTOCOL.md` describes what goes over the socket and how
//! a connection is let in.

use std::io::{self, Write};
use std::os::unix::net;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use goober_paths::PathsError;
use goober_protocol::handshake::PROTOCOL_VERSION;
use goober_secrets::{MemoryStore, SecretError, SecretStore};
use goober_trash::{FolderTrash, Trash};
use nix::sys::resource::{Resource, getrlimit};
use nix::sys::stat::{Mode, umask};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tracing::level_filters::LevelFilter;

mod auth;
pub mod bound;
mod connection;
mod daemon;
mod database;
mod error;
pub mod login;
mod peer;
mod process;
mod registry;
mod run_dir;
mod server;
mod services;
mod settings_registry;
pub mod spawn;
mod subscriptions;

pub use connection::AppOrigin;
pub use database::Database;
pub use error::StartError;
pub use registry::{MethodInfo, Registry};
pub use services::{
    Context, agents, changes, chat, chatgpt_tokens, decisions, files, handoff, inbox, models,
    plan_documents, pr_status, project_workspace, project_workspace_removal,
    project_workspace_runner, providers_litellm, review, search, settings, tasks, terminal,
    threads, workspace,
};
pub use settings_registry::Spec;
pub use subscriptions::Subscriptions;

use peer::Gatekeeper;
use run_dir::RunDir;
use server::{Limits, Server};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Environment variable for how much the engine logs: `error`, `warn`, `info`
/// (the default), `debug` or `trace`.
pub const ENV_LOG: &str = "GOOBER_LOG";

/// The directory that [`run`] would work in, for `--print-data-dir`. Nothing is
/// created and nothing is opened. A development build has none of its own, and
/// refuses as it does when it starts.
pub fn data_dir() -> Result<PathBuf, StartError> {
    let dir = goober_paths::data_dir()?;
    // Whoever asks is going to use it from another directory. This happens only
    // when HOME is empty or relative.
    if !dir.is_absolute() {
        return Err(PathsError::HomeUnset.into());
    }
    Ok(dir)
}

/// Where the engine keeps API keys.
pub type Secrets = Arc<dyn SecretStore>;

/// Where the engine puts the folders of workspaces that the user removes.
pub type TrashCan = Arc<dyn Trash>;

/// Run the engine until SIGTERM or SIGINT. With `detached` it first leaves the
/// session it was started in, and logs to a file.
///
/// `open_secrets` and `open_trash` are called once with the data directory.
/// There is no default for either, and nothing in this library can open the
/// Keychain or reach the user's Trash: only the program does that, in `main.rs`.
/// So a test that forgets to say where these are does not compile.
pub fn run(
    detached: bool,
    open_secrets: impl FnOnce(&Path) -> Result<Secrets, SecretError>,
    open_trash: impl FnOnce(&Path) -> TrashCan,
) -> Result<(), StartError> {
    run_with(detached, open_secrets, open_trash, |_, _| {})
}

/// Like [`run`], with methods of the caller's beside the engine's own, for the
/// engine's tests.
pub fn run_with(
    detached: bool,
    open_secrets: impl FnOnce(&Path) -> Result<Secrets, SecretError>,
    open_trash: impl FnOnce(&Path) -> TrashCan,
    extend: impl FnOnce(&Context, &mut Registry),
) -> Result<(), StartError> {
    let private = PrivateMask::set();
    start_log();
    if detached {
        daemon::detach()?;
    }
    let data_dir = goober_paths::data_dir()?;
    let run_dir = RunDir::lock(&data_dir)?;
    if detached {
        daemon::log_to_file(&data_dir)?;
    }
    let listener = run_dir.bind()?;
    let hooks = run_dir.bind_hooks()?;
    // Before the first thread and the first child. From here on, whatever the
    // engine creates has to be given its mode by name.
    drop(private);
    tracing::info!(version = VERSION, pid = std::process::id(), "starting");
    raise_nofile();
    let database = Database::open(&data_dir)?;
    // Before anything can start. What the last engine left running was its
    // child and ended with it.
    let lost = database.recover_orphans()?;
    if lost.terminals > 0 || lost.coding_runs > 0 {
        let (terminals, coding_runs) = (lost.terminals, lost.coding_runs);
        tracing::warn!(terminals, coding_runs, "lost with the last engine");
    }
    // After the database. Which secrets belong to a data directory can only be
    // said of one that exists, and opening the database makes sure of that.
    let secrets = open_secrets(&data_dir)?;
    let trash = open_trash(&data_dir);
    let context = Context::new(database, secrets, trash, &data_dir);
    let mut registry = services::all(&context);
    extend(&context, &mut registry);
    context.handoffs.serve();
    context.project_workspaces.serve(&context.workspace);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(async {
        // Before anybody can look at what the last engine left.
        context.chat.recover().await?;
        // While the runs that never started are still there.
        context.reviews.recover().await;
        context.agents.recover().await;
        context.project_workspaces.recover().await?;
        context.tasks.recover().await?;
        context.search.check();
        context.removal.recover_all();
        context.inbox.start();
        context.reviews.start();
        hooks.set_nonblocking(true)?;
        let hooks = UnixListener::from_std(hooks)?;
        tokio::spawn(context.agents.clone().listen(hooks));
        serve(&run_dir, listener, registry, &context, detached).await
    });
    run_dir.clear();
    runtime.shutdown_timeout(Duration::from_secs(1));
    if let Err(err) = context.database.close() {
        tracing::error!(%err, "could not close the database");
    }
    match &served {
        Ok(()) => tracing::info!("stopped"),
        Err(err) => tracing::error!(%err, "could not start"),
    }
    served
}

/// Start an engine that outlives the caller, and return once it is ready.
pub fn start_detached() -> Result<(), StartError> {
    daemon::start()
}

/// What `--print-protocol` prints.
pub fn describe_protocol() -> Value {
    // Nothing is called, so nothing is ever looked up or moved with these.
    let secrets = Arc::new(MemoryStore::new());
    let trash = Arc::new(FolderTrash::new("/dev/null"));
    let context = Context::new(Database::closed(), secrets, trash, Path::new("/"));
    json!({
        "protocol": PROTOCOL_VERSION,
        "methods": services::all(&context).methods(),
    })
}

async fn serve(
    run_dir: &RunDir,
    listener: net::UnixListener,
    registry: Registry,
    context: &Context,
    detached: bool,
) -> Result<(), StartError> {
    // Before anyone can find the engine, so that stopping it always cleans up.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    // The token goes first: whoever can connect can also read the right one.
    let token = auth::new_token()?;
    run_dir.write_token(&token)?;
    let gatekeeper = Gatekeeper::this_process();
    let server = Server::new(
        registry,
        context.subscriptions.clone(),
        context.terminals.streams(),
        token,
        gatekeeper,
        Limits::default(),
    )?;
    listener.set_nonblocking(true)?;
    let listener = UnixListener::from_std(listener)?;
    run_dir.publish_socket()?;

    let socket = run_dir.socket();
    tracing::info!(socket = %socket.display(), "ready");
    let ready = json!({"pid": std::process::id(), "socket": socket});
    // Whoever started the engine may not be listening.
    let _ = writeln!(io::stdout(), "{ready}");
    if detached {
        daemon::release_stdout()?;
    }

    let (stop, stopping) = watch::channel(false);
    let serving = tokio::spawn(Arc::new(server).serve(listener, stopping));
    let name = tokio::select! {
        _ = terminate.recv() => "SIGTERM",
        _ = interrupt.recv() => "SIGINT",
    };
    tracing::info!(signal = name, "stopping");
    stop.send_replace(true);
    // Side by side: a request can be waiting for a terminal or a reply to end,
    // and a reply that costs money must not go on while a program takes its time.
    let (served, (), (), (), (), ()) = tokio::join!(
        serving,
        context.terminals.shut_down(),
        context.agents.shut_down(),
        context.chat.shut_down(),
        context.chatgpt.shut_down(),
        context.project_workspaces.shut_down()
    );
    served.map_err(io::Error::from)?;
    Ok(())
}

/// While this exists, nothing the process creates is for anybody else. Then the
/// user's own file mode mask is back.
///
/// The mask belongs to the whole process and every child inherits it, and what
/// people make in a terminal is none of the engine's business. So this is only
/// for the start, while there is one thread and no child. It is needed for the
/// socket: `bind` takes no mode and looks at nothing but the mask.
struct PrivateMask(Mode);

impl PrivateMask {
    fn set() -> Self {
        Self(umask(Mode::S_IRWXG | Mode::S_IRWXO))
    }
}

impl Drop for PrivateMask {
    fn drop(&mut self) {
        umask(self.0);
    }
}

fn start_log() {
    let level = std::env::var(ENV_LOG).ok();
    let level = level.and_then(|level| level.parse().ok());
    // Fails when a program that embeds the engine has a log of its own.
    let _ = tracing_subscriber::fmt()
        .with_max_level(level.unwrap_or(LevelFilter::INFO))
        .with_writer(io::stderr)
        .with_target(false)
        .try_init();
}

/// Make room for a few hundred terminals. Going without is better than not
/// starting.
fn raise_nofile() {
    let raised = goober_pty::raise_nofile();
    // Read back rather than trusted.
    let soft = getrlimit(Resource::RLIMIT_NOFILE).map(|(soft, _)| soft);
    match (raised, soft) {
        (Ok(limit), Ok(soft)) => tracing::info!(before = limit.before, soft, "open file limit"),
        (Err(err), _) => tracing::warn!(%err, "could not raise the open file limit"),
        (_, Err(err)) => tracing::warn!(%err, "could not read the open file limit"),
    }
}
