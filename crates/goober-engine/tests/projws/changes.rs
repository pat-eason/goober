//! What the tests about changes share.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::{Scene, path, write};
use crate::common::wait_for;
use crate::workspace::id;

/// A workspace that Goober has made, with a repository to itself.
pub struct Tree {
    pub main: PathBuf,
    pub repository: String,
    pub project: String,
    /// That of the workspace.
    pub id: String,
    pub path: PathBuf,
}

pub fn pipe(path: &Path) {
    let _ = fs::remove_file(path);
    nix::unistd::mkfifo(path, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
}

pub fn script(path: &Path, text: &str) {
    write(path, &format!("#!/bin/sh\n{text}\n"));
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
}

impl Scene {
    /// A repository with one commit and what `prepare` adds to it, and a
    /// workspace made from it. The tests wait as long as a machine needs, except
    /// where they set another limit.
    pub fn tree(&mut self, name: &str, prepare: impl FnOnce(&Path)) -> Tree {
        let (main, repository) = self.repository(name);
        prepare(&main);
        self.app.call("test.limits", json!({}));
        self.tree_of(&main, &repository, "one")
    }

    pub fn tree_of(&mut self, main: &Path, repository: &str, name: &str) -> Tree {
        let made = self.project(repository, name, json!({}));
        assert_eq!(super::state(&made), "ready");
        Tree {
            main: main.to_owned(),
            repository: repository.to_owned(),
            project: id(&made),
            id: id(&made["workspace"]),
            path: path(&made),
        }
    }

    pub fn ask_changes(&mut self, workspace: &str, compare: &str) -> Value {
        let params = json!({"workspace_id": workspace, "compare": compare});
        self.app.ask("workspace.changes", params)
    }

    pub fn changes(&mut self, workspace: &str, compare: &str) -> Value {
        let mut answer = self.ask_changes(workspace, compare);
        assert!(answer["error"].is_null(), "{answer}");
        answer["result"].take()
    }

    /// Ask with a short limit, for something that git waits for in vain. When a
    /// slow machine needed the time for the rest too, ask with a longer one.
    pub fn with_little_time(&mut self, ask: impl Fn(&mut Self) -> Value) -> Value {
        let mut ms = 2_000;
        loop {
            let limits = json!({"changes_ms": ms, "marks_ms": ms});
            self.app.call("test.limits", limits);
            let answer = ask(self);
            if answer["error"]["code"] != "diff_timeout" || ms > 60_000 {
                self.app.call("test.limits", json!({}));
                return answer;
            }
            ms *= 3;
        }
    }

    /// The programs that the engine has started and that are still there, also
    /// those that have ended and that nobody has taken notice of.
    pub fn children(&self) -> Vec<String> {
        let ps = Command::new("/bin/ps")
            .args(["-axo", "ppid=,stat=,comm="])
            .output()
            .expect("runs ps");
        let engine = self.engine.pid().to_string();
        String::from_utf8_lossy(&ps.stdout)
            .lines()
            .filter(|line| line.split_whitespace().next() == Some(&engine))
            .map(str::to_owned)
            .collect()
    }

    pub fn wait_for_no_children(&self) {
        wait_for("the programs of the engine to end", || {
            self.children().is_empty().then_some(())
        });
    }

    /// What changed since the last commit, as `kind path`.
    pub fn changed(&mut self, workspace: &str) -> Vec<String> {
        let changes = self.changes(workspace, "uncommitted");
        assert_eq!(changes["complete"], true, "{changes}");
        kinds(&changes)
    }

    pub fn ask_diff(&mut self, workspace: &str, path: &str, more: Value) -> Value {
        let mut params = json!({
            "workspace_id": workspace, "path": path, "compare": "uncommitted",
        });
        for (field, value) in more.as_object().expect("an object") {
            params[field] = value.clone();
        }
        self.app.ask("files.diff", params)
    }

    pub fn diff(&mut self, workspace: &str, path: &str, more: Value) -> Value {
        let mut answer = self.ask_diff(workspace, path, more);
        assert!(answer["error"].is_null(), "{path}: {answer}");
        answer["result"].take()
    }

    /// The lines of a diff with the sign that git writes before each, or its
    /// state when it has none.
    pub fn lines(&mut self, workspace: &str, path: &str) -> Vec<String> {
        lines(&self.diff(workspace, path, json!({})))
    }
}

/// Each file as `kind path`.
pub fn kinds(changes: &Value) -> Vec<String> {
    let files = changes["files"].as_array();
    let files = files.unwrap_or_else(|| panic!("{changes}")).iter();
    let text = |it: &Value| it.as_str().expect("a text").to_owned();
    files
        .map(|it| format!("{} {}", text(&it["kind"]), text(&it["path"])))
        .collect()
}

/// One file of a list.
pub fn file<'a>(changes: &'a Value, path: &str) -> &'a Value {
    let files = changes["files"].as_array().expect("files");
    let found = files.iter().find(|it| it["path"] == path);
    found.unwrap_or_else(|| panic!("no {path}: {changes}"))
}

pub fn lines(diff: &Value) -> Vec<String> {
    let state = diff["state"].as_str().expect("a state");
    if state != "ok" {
        assert_eq!(diff["hunks"], json!([]), "{diff}");
        return vec![state.to_owned()];
    }
    let mut lines = Vec::new();
    for hunk in diff["hunks"].as_array().expect("hunks") {
        for part in hunk["parts"].as_array().expect("parts") {
            let sign = match part["kind"].as_str() {
                Some("context") => ' ',
                Some("added") => '+',
                Some("removed") => '-',
                other => panic!("{other:?}"),
            };
            let text = part["text"].as_str().expect("a text");
            lines.extend(text.split_inclusive('\n').map(|it| format!("{sign}{it}")));
        }
    }
    lines
}
