//! Opening a file or a whole folder with an editor of the user's own.
//!
//! Only when the user clicks on it. Which editors there are is written down here,
//! and an app counts only where apps are installed, so nothing in a workspace can
//! say what is started. The file goes to it as one argument, through macOS's own
//! `open`, which starts nothing but that app: a script is shown and never run.
//!
//! A file goes there alone. A folder can hold what an editor runs as soon as it has
//! it open, such as its tasks, and a coding tool or whoever wrote the repository can
//! have put it there. So the user is told before the first time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use goober_protocol::editors::{EditorInfo, EditorList, OpenInEditor};
use goober_protocol::message::{Empty, ErrorBody};
use nix::sys::signal::Signal;
use tokio::time::timeout;

use super::files::{Files, FilesError, Place};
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
    /// It looks for a project in the folders above a file, and opens all of it.
    finds_project: bool,
}

const fn editor(id: &'static str, name: &'static str, apps: &'static [&'static str]) -> Editor {
    Editor {
        id,
        name,
        apps,
        finds_project: false,
    }
}

const fn jetbrains(id: &'static str, name: &'static str, apps: &'static [&'static str]) -> Editor {
    Editor {
        finds_project: true,
        ..editor(id, name, apps)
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
    jetbrains("intellij", "IntelliJ IDEA", &["IntelliJ IDEA.app", "IntelliJ IDEA Ultimate.app", "IntelliJ IDEA CE.app"]),
    jetbrains("webstorm", "WebStorm", &["WebStorm.app"]),
    jetbrains("pycharm", "PyCharm", &["PyCharm.app", "PyCharm Professional Edition.app", "PyCharm CE.app"]),
    jetbrains("goland", "GoLand", &["GoLand.app"]),
    jetbrains("rustrover", "RustRover", &["RustRover.app"]),
    jetbrains("rubymine", "RubyMine", &["RubyMine.app"]),
    jetbrains("phpstorm", "PhpStorm", &["PhpStorm.app"]),
    editor("nova", "Nova", &["Nova.app"]),
    editor("bbedit", "BBEdit", &["BBEdit.app"]),
    editor("textmate", "TextMate", &["TextMate.app"]),
    editor("xcode", "Xcode", &["Xcode.app"]),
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

/// Files that an editor opens as a whole project, in small letters. Whatever the
/// project can run, they can.
const PROJECT_FILES: &[&str] = &["package.swift"];
/// The same for what a name ends in. Some are folders that look like a file, and
/// what is in them opens them.
const PROJECT_KINDS: &[&str] = &[
    "code-workspace",
    "sublime-project",
    "sublime-workspace",
    "xcodeproj",
    "xcworkspace",
    "playground",
    "swiftpm",
    "novaproject",
    "bbproject",
    "bbprojectd",
    "tmproj",
    "tmbundle",
];

/// `path` is of the workspace, and not of the drive.
fn is_project(path: &Path) -> bool {
    path.iter().any(|step| {
        let step = step.to_string_lossy().to_lowercase();
        let kind = step.rsplit_once('.').map_or("", |(_, kind)| kind);
        PROJECT_KINDS.contains(&kind) || PROJECT_FILES.contains(&step.as_str())
    })
}

/// Copies are the same service.
#[derive(Clone)]
pub struct Editors {
    files: Files,
    mac: Arc<Mac>,
    /// The workspaces of which the user has heard what this editor can do with
    /// them, and wants it. Until the engine ends.
    agreed: Arc<Mutex<HashSet<(String, &'static str)>>>,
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

    /// Where this editor is, and in the how manyth of the folders with apps.
    fn find(&self, editor: &Editor) -> Option<(usize, PathBuf)> {
        let is_app = |(_, app): &(usize, PathBuf)| app.join("Contents/Info.plist").is_file();
        let places = self.apps.iter().enumerate();
        places
            .flat_map(|(at, folder)| editor.apps.iter().map(move |app| (at, folder.join(app))))
            .find(is_app)
    }
}

impl Editors {
    pub(crate) fn new(files: Files, data_dir: &Path) -> Self {
        Self {
            files,
            mac: Arc::new(Mac::new(data_dir)),
            agreed: Arc::default(),
        }
    }

    pub async fn list(&self) -> EditorList {
        let mac = self.mac.clone();
        let find = move || {
            let found = |it| Some((mac.find(it)?.0, it));
            let mut known: Vec<_> = KNOWN.iter().filter_map(found).collect();
            // Any program of the user's can put an app into their own folder. The first
            // of these is taken without asking, so that one doesn't come before others.
            known.sort_by_key(|(at, _)| *at);
            let info = |(_, it): (usize, &Editor)| EditorInfo {
                id: it.id.to_owned(),
                name: it.name.to_owned(),
            };
            known.into_iter().map(info).collect()
        };
        let items = tokio::task::spawn_blocking(find).await;
        EditorList {
            items: items.unwrap_or_default(),
        }
    }

    pub async fn open(&self, params: OpenInEditor) -> Result<(), FilesError> {
        let editor = KNOWN.iter().find(|it| it.id == params.editor);
        let Some((editor, (_, app))) = editor.and_then(|it| Some((it, self.mac.find(it)?))) else {
            return Err(refused(
                "editor_not_found",
                "this editor is not on this Mac",
            ));
        };
        let names_project = params
            .path
            .as_ref()
            .is_some_and(|it| is_project(Path::new(it)));
        let place = self.files.place(&params.workspace_id, params.path).await?;
        let (path, can_run) = match place {
            Place::File(file) => (file, names_project || editor.finds_project),
            Place::Folder(folder) => (folder, true),
        };
        if can_run && !self.has_agreed((params.workspace_id, editor.id), params.may_run) {
            return Err(refused(
                "editor_may_run",
                "this editor can run what is set up in this folder, and the user has not agreed to that",
            ));
        }
        // It is absolute, so it can't be taken for an option.
        let started = self.start(vec!["-a".into(), app, path]).await;
        match started {
            Ok(true) => Ok(()),
            Ok(false) => Err(did_not_open()),
            Err(err) => {
                tracing::warn!(%err, "could not start what opens an editor");
                Err(did_not_open())
            }
        }
    }

    /// `now` is that the user agrees with this.
    fn has_agreed(&self, to: (String, &'static str), now: bool) -> bool {
        let mut agreed = self.agreed.lock().unwrap_or_else(PoisonError::into_inner);
        if now {
            agreed.insert(to);
            return true;
        }
        agreed.contains(&to)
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
    fn what_opens_as_a_project() {
        for path in [
            "shop.code-workspace",
            "ios/Shop.xcodeproj/project.pbxproj",
            "ios/SHOP.XCWORKSPACE",
            "Package.swift",
            "Shop.novaproject/Configuration.json",
        ] {
            assert!(is_project(Path::new(path)), "{path}");
        }
        for path in [
            "src/a.ts",
            "tmproj",
            "Package.swift.md",
            "xcodeproj/a",
            ".env",
            "",
        ] {
            assert!(!is_project(Path::new(path)), "{path}");
        }
    }
}
