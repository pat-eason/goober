//! Opening a file or a whole folder with an editor of the user's own.
//!
//! Only when the user clicks on it. Which editors there are is written down here,
//! and an app counts only where apps are installed, so nothing in a workspace can
//! say what is started. The file goes to it as one argument, through macOS's own
//! `open`, which starts nothing but that app: a script is shown and never run.
//!
//! With the file comes its folder. The editor then has the project open, and not
//! one file without anything around it. Whether it trusts that project is
//! between it and the user.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use goober_protocol::editors::{EditorInfo, EditorList, OpenInEditor};
use goober_protocol::message::{Empty, ErrorBody};
use nix::sys::signal::Signal;
use tokio::time::timeout;

use super::files::{Files, FilesError};
use super::workspace::WorkspaceError;
use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::spawn::{Environment, Program, SpawnError};

/// It hands the work to macOS and ends.
const WAIT: Duration = Duration::from_secs(10);
const GRACE: Duration = Duration::from_secs(1);

struct Editor {
    id: &'static str,
    name: &'static str,
    /// What the app is called where apps are installed. The first that is there.
    apps: &'static [&'static str],
    takes: Takes,
}

#[derive(PartialEq, Eq)]
enum Takes {
    /// Opens the folder as a project, with the file in it.
    FolderAndFile,
    /// Would open a window for each.
    One,
}

const fn editor(id: &'static str, name: &'static str, apps: &'static [&'static str]) -> Editor {
    Editor {
        id,
        name,
        apps,
        takes: Takes::FolderAndFile,
    }
}

/// In the order in which one is taken when the user has chosen none.
#[rustfmt::skip]
const KNOWN: &[Editor] = &[
    editor("vscode", "Visual Studio Code", &["Visual Studio Code.app"]),
    editor("cursor", "Cursor", &["Cursor.app"]),
    editor("zed", "Zed", &["Zed.app"]),
    editor("windsurf", "Windsurf", &["Windsurf.app"]),
    editor("vscode_insiders", "VS Code Insiders", &["Visual Studio Code - Insiders.app"]),
    editor("vscodium", "VSCodium", &["VSCodium.app"]),
    editor("sublime", "Sublime Text", &["Sublime Text.app"]),
    editor("intellij", "IntelliJ IDEA", &["IntelliJ IDEA.app", "IntelliJ IDEA Ultimate.app", "IntelliJ IDEA CE.app"]),
    editor("webstorm", "WebStorm", &["WebStorm.app"]),
    editor("pycharm", "PyCharm", &["PyCharm.app", "PyCharm Professional Edition.app", "PyCharm CE.app"]),
    editor("goland", "GoLand", &["GoLand.app"]),
    editor("rustrover", "RustRover", &["RustRover.app"]),
    editor("rubymine", "RubyMine", &["RubyMine.app"]),
    editor("phpstorm", "PhpStorm", &["PhpStorm.app"]),
    editor("nova", "Nova", &["Nova.app"]),
    Editor { takes: Takes::One, ..editor("bbedit", "BBEdit", &["BBEdit.app"]) },
    editor("textmate", "TextMate", &["TextMate.app"]),
    Editor { takes: Takes::One, ..editor("xcode", "Xcode", &["Xcode.app"]) },
];

/// What the setting `tools.editor` can be: these, or the first one that is there.
pub(crate) const CHOICES: &[&str] = &[
    "first",
    "vscode",
    "cursor",
    "zed",
    "windsurf",
    "vscode_insiders",
    "vscodium",
    "sublime",
    "intellij",
    "webstorm",
    "pycharm",
    "goland",
    "rustrover",
    "rubymine",
    "phpstorm",
    "nova",
    "bbedit",
    "textmate",
    "xcode",
];

/// Copies are the same service.
#[derive(Clone)]
pub struct Editors {
    files: Files,
    mac: Arc<Mac>,
}

/// Where this Mac has its apps, and what opens them.
struct Mac {
    apps: Vec<PathBuf>,
    open: PathBuf,
}

impl Mac {
    #[cfg(not(any(debug_assertions, feature = "test-providers")))]
    fn new(_: &Path) -> Self {
        let mut apps = vec![PathBuf::from("/Applications")];
        apps.extend(std::env::home_dir().map(|home| home.join("Applications")));
        Self {
            apps,
            open: PathBuf::from("/usr/bin/open"),
        }
    }

    /// Tests start development builds, and they never open an app of whoever
    /// runs them. Such a build has a folder with apps in its data directory, and
    /// what opens them is in there too.
    #[cfg(any(debug_assertions, feature = "test-providers"))]
    fn new(data_dir: &Path) -> Self {
        let apps = data_dir.join("applications");
        Self {
            open: apps.join("open"),
            apps: vec![apps],
        }
    }

    /// Where this editor is.
    fn find(&self, editor: &Editor) -> Option<PathBuf> {
        let is_app = |app: &PathBuf| app.join("Contents/Info.plist").is_file();
        let places = self.apps.iter();
        places
            .flat_map(|folder| editor.apps.iter().map(|app| folder.join(app)))
            .find(is_app)
    }
}

/// All that is said to `open`. Every path is absolute, so none can be taken for
/// an option.
fn arguments(app: PathBuf, takes: &Takes, folder: PathBuf, file: Option<PathBuf>) -> Vec<PathBuf> {
    let mut args = vec![PathBuf::from("-a"), app];
    if file.is_none() || *takes == Takes::FolderAndFile {
        args.push(folder);
    }
    args.extend(file);
    args
}

impl Editors {
    pub(crate) fn new(files: Files, data_dir: &Path) -> Self {
        Self {
            files,
            mac: Arc::new(Mac::new(data_dir)),
        }
    }

    pub async fn list(&self) -> EditorList {
        let mac = self.mac.clone();
        let find = move || {
            let known = KNOWN.iter().filter(|it| mac.find(it).is_some());
            let info = |it: &Editor| EditorInfo {
                id: it.id.to_owned(),
                name: it.name.to_owned(),
            };
            known.map(info).collect()
        };
        let items = tokio::task::spawn_blocking(find).await;
        EditorList {
            items: items.unwrap_or_default(),
        }
    }

    pub async fn open(&self, params: OpenInEditor) -> Result<(), FilesError> {
        let editor = KNOWN.iter().find(|it| it.id == params.editor);
        let app = editor.and_then(|it| Some((self.mac.find(it)?, &it.takes)));
        let Some((app, takes)) = app else {
            return Err(refused(
                "editor_not_found",
                "this editor is not on this Mac",
            ));
        };
        let (folder, file) = self.files.place(&params.workspace_id, params.path).await?;
        let started = self.start(arguments(app, takes, folder, file)).await;
        match started {
            Ok(true) => Ok(()),
            Ok(false) => Err(did_not_open()),
            Err(err) => {
                tracing::warn!(%err, "could not start what opens an editor");
                Err(did_not_open())
            }
        }
    }

    /// Whether macOS has taken it on.
    async fn start(&self, args: Vec<PathBuf>) -> Result<bool, SpawnError> {
        let env = Environment::new()
            .inherit(["HOME", "USER", "TMPDIR", "LANG"])?
            .set("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")?;
        let mut child = Program::new(&self.mac.open, env).args(args).spawn()?;
        match timeout(WAIT, child.wait()).await {
            Ok(status) => Ok(status.is_ok_and(|it| it.success())),
            Err(_) => {
                if let Err(err) = child.stop(Signal::SIGTERM, GRACE).await {
                    tracing::warn!(%err, "could not wait for what opens an editor");
                }
                Ok(false)
            }
        }
    }
}

fn refused(code: &'static str, message: &'static str) -> FilesError {
    WorkspaceError::refused(code, message)
}

fn did_not_open() -> FilesError {
    refused("editor_did_not_open", "macOS did not open the editor")
}

/// Everything the app can ask this service for. `AppOrigin` keeps it for the
/// user: neither an agent nor a tool has a way here.
pub(super) fn register(registry: &mut Registry, editors: &Editors) {
    let it = editors.clone();
    registry.method("editors.list", move |_: AppOrigin, _: Empty| {
        let it = it.clone();
        async move { Ok::<_, ErrorBody>(it.list().await) }
    });
    let it = editors.clone();
    registry.method("editors.open", move |_: AppOrigin, params: OpenInEditor| {
        let it = it.clone();
        async move {
            let done = it.open(params).await;
            done.map(|()| Empty {}).map_err(ErrorBody::from)
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editor_can_be_chosen() {
        let ids = KNOWN.iter().map(|it| it.id);
        let choices: Vec<_> = ["first"].into_iter().chain(ids).collect();
        assert_eq!(choices, CHOICES);
    }

    #[test]
    fn the_file_comes_with_its_folder() {
        let args = |takes, file: Option<&str>| {
            let file = file.map(PathBuf::from);
            let args = arguments("/A/Zed.app".into(), &takes, "/w".into(), file);
            let args = args.iter().map(|it| it.display().to_string());
            args.collect::<Vec<_>>().join(" ")
        };
        let both = Takes::FolderAndFile;
        assert_eq!(args(both, Some("/w/-n.ts")), "-a /A/Zed.app /w /w/-n.ts");
        assert_eq!(args(Takes::One, Some("/w/a.ts")), "-a /A/Zed.app /w/a.ts");
        assert_eq!(args(Takes::One, None), "-a /A/Zed.app /w");
    }
}
