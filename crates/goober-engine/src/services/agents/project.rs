//! Where a project has settings of a coding tool's own.
//!
//! A repository can bring a folder such as `.codex/`, with settings and hooks of
//! its own. They do nothing unless the user trusts them in the tool, but the
//! user should see that they are there before a run starts. So this says where
//! they are, and nothing else: no file in them is opened, and none is judged.
//!
//! Which folders count is the tool's rule (`docs/CODEX.md`, fact 5): every one
//! from the project root, the nearest folder with `.git`, down to the run's
//! folder, and in a build worktree also those of the main checkout at the same
//! places. The one in the home folder is the tool's own and is never looked at.

use std::fs;
use std::path::{Path, PathBuf};

use goober_protocol::agents::{ProjectToolSettings, ProjectToolSettingsFound};

use crate::services::workspace::WorkspaceError;

use super::{Agents, real_folder, refused, tool};

impl Agents {
    /// The folders of a tool's own settings, for a run in this folder.
    pub async fn project_settings(
        &self,
        params: ProjectToolSettings,
    ) -> Result<ProjectToolSettingsFound, WorkspaceError> {
        let adapter = tool::adapter(&params.tool)?;
        let folder = match params.folder {
            Some(folder) => Some(real_folder(folder).await?),
            None => None,
        };
        let project = params.project_id;
        let trees = self.read(move |r| trees(r, &project)).await?;
        let Some(name) = adapter.project_folder() else {
            return Ok(ProjectToolSettingsFound {
                folders: Vec::new(),
            });
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let looked = tokio::task::spawn_blocking(move || {
            let (workspace, tree) = place(&trees, folder.as_deref())?;
            let folder = folder.map_or_else(|| tree.clone(), PathBuf::from);
            let found = own_folders(&folder, &tree, workspace.as_deref(), name, home.as_deref());
            Ok::<_, WorkspaceError>(found)
        });
        let folders = looked.await.unwrap_or_else(|_| Ok(Vec::new()))?;
        Ok(ProjectToolSettingsFound {
            folders: folders
                .into_iter()
                .map(|it| it.to_string_lossy().into_owned())
                .collect(),
        })
    }
}

/// The project's workspace first, then its build worktrees, as far as they are
/// on the drive.
fn trees(
    db: &impl crate::services::workspace::Rows,
    project: &str,
) -> Result<Vec<String>, WorkspaceError> {
    let found = db.one("SELECT 1 FROM project WHERE id = ?1", [project], |_| Ok(()))?;
    found.ok_or_else(|| refused("project_not_found", "there is no such project"))?;
    let paths: Vec<Option<String>> = db.rows(
        "SELECT path FROM workspace WHERE project_id = ?1
         UNION ALL SELECT path FROM build_worktree WHERE project_id = ?1",
        [project],
        |row| row.get(0),
    )?;
    Ok(paths.into_iter().flatten().collect())
}

/// The main checkout, when the folder is in a build worktree, and the tree that
/// holds the folder.
fn place(
    trees: &[String],
    folder: Option<&str>,
) -> Result<(Option<PathBuf>, PathBuf), WorkspaceError> {
    let inside = |root: &&String| {
        folder.is_none_or(|folder| {
            let rest = folder.strip_prefix(root.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    let tree = trees.iter().find(inside).ok_or_else(|| {
        refused(
            "folder_not_in_project",
            "folder: not in the workspace of this project, or in one of its build worktrees",
        )
    })?;
    let workspace = trees.first().filter(|it| *it != tree).map(PathBuf::from);
    Ok((workspace, PathBuf::from(tree)))
}

/// What the tool would read, from the outermost in. Only the names of folders
/// are looked at, without following a link.
fn own_folders(
    folder: &Path,
    tree: &Path,
    workspace: Option<&Path>,
    name: &str,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    // The tool stops at the nearest folder with `.git`. Without one it reads
    // only the folder itself.
    let ancestors: Vec<&Path> = folder.ancestors().collect();
    let root = ancestors
        .iter()
        .position(|it| fs::symlink_metadata(it.join(".git")).is_ok());
    let chain = match root {
        Some(root) => &ancestors[..=root],
        None => &ancestors[..1],
    };
    let mut found = Vec::new();
    for dir in chain.iter().rev() {
        let mut places = vec![dir.join(name)];
        // A build worktree takes hooks from the main checkout too.
        if let Some(workspace) = workspace
            && let Ok(rest) = dir.strip_prefix(tree)
        {
            places.push(workspace.join(rest).join(name));
        }
        for place in places {
            // The tool's own folder, with its sign-in. Never.
            if home.is_some_and(|home| place.parent() == Some(home)) {
                continue;
            }
            let there = fs::symlink_metadata(&place);
            if there.is_ok_and(|it| it.is_dir() || it.file_type().is_symlink())
                && !found.contains(&place)
            {
                found.push(place);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_a_tool_would_read() {
        let dir = tempfile::tempdir().expect("a folder");
        let home = dir.path().join("home");
        let repo = home.join("repo");
        let deep = repo.join("a/b");
        let worktree = dir.path().join("worktree");
        for made in [
            home.join(".codex"),
            repo.join(".git"),
            repo.join(".codex"),
            deep.join(".codex"),
            worktree.join("a/b"),
        ] {
            fs::create_dir_all(made).expect("makes");
        }
        fs::write(worktree.join(".git"), "gitdir: x").expect("writes");
        fs::create_dir_all(worktree.join("a/.codex")).expect("makes");
        let found = own_folders(&deep, &repo, None, ".codex", Some(&home));
        assert_eq!(found, [repo.join(".codex"), deep.join(".codex")]);
        // In a build worktree, those of the main checkout as well.
        let found = own_folders(
            &worktree.join("a/b"),
            &worktree,
            Some(&repo),
            ".codex",
            Some(&home),
        );
        assert_eq!(
            found,
            [
                repo.join(".codex"),
                worktree.join("a/.codex"),
                deep.join(".codex")
            ]
        );
        // Without `.git` only the folder itself; and never the home folder's.
        let found = own_folders(&home, &home, None, ".codex", Some(&home));
        assert!(found.is_empty(), "{found:?}");
        let loose = dir.path().join("loose");
        fs::create_dir_all(loose.join(".codex")).expect("makes");
        assert_eq!(
            own_folders(&loose, &loose, None, ".codex", None),
            [loose.join(".codex")]
        );
    }
}
