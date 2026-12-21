//! What git says about the names in one folder, for a list of files. Both
//! answers are only a help for the eye: whoever asks shows every name when there
//! is none.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use goober_files::open::check_path;

use crate::changes::records;
use crate::checkout::Checkout;
use crate::error::Refused;
use crate::git::{Answer, Git, TOO_LARGE};
use crate::look::Look;
use crate::repository::UNREADABLE;

/// Compared with the last commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The file is not as in the commit, or something in the folder is not.
    Changed,
    /// The next commit will have it.
    Added,
    /// Git does not know it.
    Untracked,
    /// Git was told to leave it alone, by `.gitignore` or something like it.
    Ignored,
}

/// The marks of what is in one folder.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The folder itself has this one, and so has everything in it that has none
    /// of its own.
    all: Option<Mark>,
    names: HashMap<Vec<u8>, Mark>,
}

impl Marks {
    /// None for a name that is as in the commit.
    pub fn of(&self, name: &str) -> Option<Mark> {
        // In a folder that is new, git still ignores what it ignores elsewhere.
        self.names.get(name.as_bytes()).copied().or(self.all)
    }
}

/// None when this is not what `git status --porcelain=v2 -z` prints. `folder`
/// is a path for git, without a slash at its end.
fn marks(answer: &Answer, folder: &[u8]) -> Option<Marks> {
    let mut marks = Marks::default();
    for record in records(answer) {
        // See `changes::status`.
        let (count, mark) = match record[0] {
            b'1' if record.get(2..4)?.contains(&b'A') => (9, Mark::Added),
            b'1' => (9, Mark::Changed),
            b'u' => (11, Mark::Changed),
            b'?' => (2, Mark::Untracked),
            b'!' => (2, Mark::Ignored),
            b'#' => continue,
            _ => return None,
        };
        let path = record.splitn(count, |byte| *byte == b' ').nth(count - 1)?;
        let path = path.strip_suffix(b"/").unwrap_or(path);
        let is_new = matches!(mark, Mark::Untracked | Mark::Ignored);
        let Some(inside) = below(path, folder) else {
            if is_new && (path == folder || below(folder, path).is_some()) {
                marks.all = Some(mark);
            }
            continue;
        };
        match inside.iter().position(|byte| *byte == b'/') {
            None => {
                marks.names.entry(inside.to_vec()).or_insert(mark);
            }
            // An ignored file does not make its folder another one.
            Some(_) if mark == Mark::Ignored => {}
            Some(slash) => {
                let name = inside[..slash].to_vec();
                marks.names.insert(name, Mark::Changed);
            }
        }
    }
    Some(marks)
}

/// The way from a folder to something in it.
fn below<'a>(path: &'a [u8], folder: &[u8]) -> Option<&'a [u8]> {
    match folder {
        b"" => Some(path),
        _ => path.strip_prefix(folder)?.strip_prefix(b"/"),
    }
}

impl Git {
    /// Say what git thinks of what is in one folder of a checkout. An empty path
    /// is the folder of the workspace.
    pub async fn marks(&self, checkout: &Arc<Checkout>, folder: &str) -> Result<Marks, Refused> {
        if !folder.is_empty() {
            check_path(folder)?;
        }
        let look = Look::new(self, checkout, self.limits().marks);
        let folder = checkout.for_git(folder);
        let folder = folder.trim_end_matches('/');
        let mut question = vec![
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
            "--no-renames",
            "--ignore-submodules=dirty",
            "--",
        ];
        question.extend((!folder.is_empty()).then_some(folder));
        let asked = look.read_files(look.left()?, look.output(), &[], &question);
        let (answer, _) = asked.await?;
        if answer.cut {
            return Err(TOO_LARGE);
        }
        if !answer.worked() {
            return Err(answer.failure(UNREADABLE));
        }
        look.check_in_place().await?;
        marks(&answer, folder.as_bytes()).ok_or(UNREADABLE)
    }

    /// Say which of these paths in a checkout git ignores. They need not exist.
    pub async fn ignored(
        &self,
        checkout: &Arc<Checkout>,
        paths: &[String],
    ) -> Result<Vec<bool>, Refused> {
        // The folder of the workspace has no name in it.
        let named = |path: &String| (!path.is_empty()).then(|| checkout.for_git(path));
        let paths: Vec<_> = paths.iter().map(named).collect();
        let asked: Vec<_> = paths.iter().flatten().cloned().collect();
        if asked.is_empty() {
            return Ok(vec![false; paths.len()]);
        }
        let look = Look::new(self, checkout, self.limits().marks);
        let answer = look.check_ignore(&asked).await?;
        if answer.cut {
            return Err(TOO_LARGE);
        }
        // One means that none of them is.
        if !matches!(answer.code, Some(0 | 1)) {
            return Err(answer.failure(UNREADABLE));
        }
        look.check_in_place().await?;
        let ignored: HashSet<_> = records(&answer)
            .filter_map(|path| path.strip_prefix(b"./"))
            .collect();
        let is_ignored = |path: &Option<String>| {
            let path = path.as_ref().map(String::as_bytes);
            path.is_some_and(|path| ignored.contains(path))
        };
        Ok(paths.iter().map(is_ignored).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_of_a_folder() {
        let tail = "N... 100644 100644 100644 1 2";
        let records = [
            format!("1 .M {tail} a b"),
            format!("1 A. {tail} new"),
            format!("1 .A {tail} soon"),
            format!("1 .D {tail} src/deep/gone"),
            "u UU N... 1 1 1 1 1 2 3 both".to_owned(),
            "? un/".to_owned(),
            "? lib/one".to_owned(),
            "! un/deep/.env".to_owned(),
            "! .env".to_owned(),
            "! dist/".to_owned(),
            "! src/out/".to_owned(),
        ];
        let answer = Answer::of(format!("{}\0", records.join("\0")).as_bytes());
        let top = marks(&answer, b"").expect("reads");
        for (name, mark) in [
            ("a b", Some(Mark::Changed)),
            ("new", Some(Mark::Added)),
            ("soon", Some(Mark::Added)),
            ("src", Some(Mark::Changed)),
            ("both", Some(Mark::Changed)),
            ("un", Some(Mark::Untracked)),
            ("lib", Some(Mark::Changed)),
            (".env", Some(Mark::Ignored)),
            ("dist", Some(Mark::Ignored)),
            ("README", None),
        ] {
            assert_eq!(top.of(name), mark, "{name}");
        }
        let src = marks(&answer, b"src").expect("reads");
        assert_eq!(src.of("deep"), Some(Mark::Changed));
        assert_eq!(src.of("out"), Some(Mark::Ignored));
        assert_eq!(src.of("a b"), None);
        // Everything in it has the mark of the folder, but for what is ignored.
        let new = marks(&answer, b"un").expect("reads");
        assert_eq!(new.of("deep"), Some(Mark::Untracked));
        let new = marks(&answer, b"un/deep").expect("reads");
        assert_eq!(new.of(".env"), Some(Mark::Ignored));
        for (folder, mark) in [
            (&b"un"[..], Some(Mark::Untracked)),
            (b"un/deep", Some(Mark::Untracked)),
            (b"dist/x", Some(Mark::Ignored)),
            (b"under", None),
            (b"new/x", None),
        ] {
            assert_eq!(marks(&answer, folder).expect("reads").of("x"), mark);
        }
        assert_eq!(marks(&Answer::of(b"nonsense\0"), b""), None);
        assert_eq!(marks(&Answer::of(b"1 \0"), b""), None);
        assert_eq!(marks(&Answer::of(b""), b""), Some(Marks::default()));
    }
}
