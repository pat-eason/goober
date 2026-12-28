//! Which programs git starts to read a file, when somebody looks at changes.
//!
//! A filter (`filter.<name>.clean`, `.smudge` and `.process`) is a program that
//! stands between a file and git. Which files it is for is in `.gitattributes`,
//! and what it is called in the settings. An agent that works in a workspace can
//! write to both, and Goober looks at the changes by itself. So a filter runs
//! here only when the user has set it up for all repositories, as `git lfs
//! install` does. Any other is given to git as empty.
//!
//! - A setting is the user's when git says that it is one of the user or of the
//!   computer, and the file it is in belongs to neither the workspace nor its
//!   repository. Every other setting is the repository's: those in its own files,
//!   in those of one worktree, and in files that these include.
//!   Apple's git ships settings of its own, and of those it says `unknown`. They
//!   count when the file is the system's.
//! - When a repository names a filter that the user has too, the user's runs, if
//!   it has a `process`. Git LFS does.
//! - This goes into variables and not into arguments, because in an argument a
//!   name with `=` in it is cut off there.
//!
//! The settings are read again before each command that reads files. A program
//! that changes them in the moment between can still get its filter in.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::error::Refused;
use crate::git::Variable;
use crate::repository::{UNREADABLE, check_no_hook};

/// Lists every setting with where it comes from. [`Filters::read`] takes the
/// answer.
pub(crate) const QUESTION: [&str; 5] = ["config", "--list", "--show-scope", "--show-origin", "-z"];

/// More filters than any repository has.
const MOST: usize = 500;

/// How the settings of a filter end, and what each is when the filter is off.
const PARTS: [(&str, &str); 4] = [
    (".clean", ""),
    (".smudge", ""),
    (".process", ""),
    (".required", "false"),
];

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Filters {
    /// What makes git leave the filters of the repository alone.
    pub(crate) variables: Vec<Variable>,
    /// There are some that are off.
    pub(crate) are_off: bool,
}

/// The parts of one filter that somebody has set, as [`PARTS`] has them.
type Set = [Option<Vec<u8>>; PARTS.len()];

impl Filters {
    /// `places` are the folders whose files are not the user's settings. Looks at
    /// the drive.
    pub(crate) fn read(answer: &[u8], places: &[PathBuf]) -> Result<Self, Refused> {
        let mut users: BTreeMap<&[u8], Set> = BTreeMap::new();
        let mut others: BTreeSet<&[u8]> = BTreeSet::new();
        for setting in listed(answer, places)? {
            let Some((filter, part)) = filter_in(setting.name) else {
                continue;
            };
            if setting.of == Whose::Users {
                // Without a value it says yes.
                let value = setting.value.unwrap_or(b"true").to_vec();
                users.entry(filter).or_default()[part] = Some(value);
            } else {
                others.insert(filter);
            }
        }
        if others.len() > MOST {
            return Err(Refused::new(
                "repository_too_large",
                "the git settings of this repository define more filters than Goober can turn off",
            ));
        }

        let mut settings = Vec::new();
        let mut are_off = false;
        for filter in others {
            // Git takes a `process` before a `clean`, also when that is empty. So
            // one that the user has not set cannot be taken away again, and the
            // rest of the user's filter would be of no use.
            let own = users.get(filter).filter(|it| is_set(&it[PROCESS]));
            are_off |= own.is_none();
            for (index, (part, off)) in PARTS.iter().enumerate() {
                let name = [b"filter.", filter, part.as_bytes()].concat();
                let own = own.and_then(|it| it[index].clone());
                settings.push((name, own.unwrap_or_else(|| off.as_bytes().to_vec())));
            }
        }
        Ok(Self {
            variables: variables(settings),
            are_off,
        })
    }
}

/// Whose a setting is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whose {
    Users,
    Repositorys,
    /// It came with the command. Goober's own do.
    Commands,
}

pub(crate) struct Setting<'a> {
    pub(crate) of: Whose,
    pub(crate) name: &'a [u8],
    /// None when there is only the name.
    pub(crate) value: Option<&'a [u8]>,
}

/// All settings in the answer to [`QUESTION`]. Refused if hooks are among them.
/// `places` are the folders whose files are not the user's settings. Looks at the
/// drive.
pub(crate) fn listed<'a>(
    answer: &'a [u8],
    places: &[PathBuf],
) -> Result<Vec<Setting<'a>>, Refused> {
    let mut parts: Vec<_> = answer.split(|byte| *byte == 0).collect();
    // What comes after the last zero.
    let ends_well = parts.pop().is_some_and(<[u8]>::is_empty);
    // Goober's own settings are always in it.
    if !ends_well || parts.is_empty() || parts.len() % 3 != 0 {
        return Err(UNREADABLE);
    }
    let mut known = HashMap::new();
    let mut all = Vec::with_capacity(parts.len() / 3);
    for setting in parts.chunks_exact(3) {
        let [scope, origin, text] = setting else {
            return Err(UNREADABLE);
        };
        let mut words = text.splitn(2, |byte| *byte == b'\n');
        let (name, value) = (words.next().unwrap_or_default(), words.next());
        check_no_hook(&String::from_utf8_lossy(name))?;
        let of = match *scope {
            b"command" => Whose::Commands,
            b"system" | b"global" | b"unknown" => {
                let is_users = known.entry((*scope, *origin)).or_insert_with(|| {
                    // Apple's git has a file of its own beside those of the user and
                    // of the computer, and says of no other that it does not know.
                    is_elsewhere(origin, places) && (*scope != b"unknown" || is_the_systems(origin))
                });
                if *is_users {
                    Whose::Users
                } else {
                    Whose::Repositorys
                }
            }
            _ => Whose::Repositorys,
        };
        all.push(Setting { of, name, value });
    }
    Ok(all)
}

/// Where `process` is in [`PARTS`].
const PROCESS: usize = 2;

fn is_set(value: &Option<Vec<u8>>) -> bool {
    value.as_ref().is_some_and(|it| !it.is_empty())
}

/// The name of a filter and the part of it that this setting is about.
fn filter_in(name: &[u8]) -> Option<(&[u8], usize)> {
    let name = name.strip_prefix(b"filter.")?;
    let dot = name.iter().rposition(|byte| *byte == b'.')?;
    let part = PARTS
        .iter()
        .position(|(part, _)| part.as_bytes() == &name[dot..])?;
    Some((&name[..dot], part))
}

fn file_in(origin: &[u8]) -> PathBuf {
    let path = origin.strip_prefix(b"file:").unwrap_or_default();
    PathBuf::from(OsString::from_vec(path.to_vec()))
}

/// Whether nobody but the system can have written the file.
fn is_the_systems(origin: &[u8]) -> bool {
    fs::metadata(file_in(origin)).is_ok_and(|it| it.uid() == 0 && it.mode() & 0o022 == 0)
}

/// Whether the file that a setting is in belongs to nothing that somebody works
/// in. The user's own file can be a link into a repository.
fn is_elsewhere(origin: &[u8], places: &[PathBuf]) -> bool {
    let path = file_in(origin);
    let is_in = |path: &Path| places.iter().any(|place| path.starts_with(place));
    path.is_absolute() && !is_in(&path) && fs::canonicalize(&path).is_ok_and(|real| !is_in(&real))
}

/// Settings as git takes them from its environment.
pub(crate) fn variables(settings: Vec<(Vec<u8>, Vec<u8>)>) -> Vec<Variable> {
    let mut variables = vec![("GIT_CONFIG_COUNT".into(), settings.len().to_string().into())];
    for (number, (name, value)) in settings.into_iter().enumerate() {
        let (name, value) = (OsString::from_vec(name), OsString::from_vec(value));
        variables.push((format!("GIT_CONFIG_KEY_{number}").into(), name));
        variables.push((format!("GIT_CONFIG_VALUE_{number}").into(), value));
    }
    variables
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::testing::temp_dir;

    /// What git would print for these, each a scope, a file and a setting.
    fn listed(settings: &[(&str, &Path, &str)]) -> Vec<u8> {
        let mut answer = Vec::new();
        for (scope, file, setting) in settings {
            answer.extend(format!("{scope}\0file:{}\0{setting}\0", file.display()).bytes());
        }
        answer
    }

    /// The settings that are given to git, as `name=value`.
    fn given(filters: &Filters) -> Vec<String> {
        let text = |it: &OsString| it.to_str().expect("text").to_owned();
        let count = text(&filters.variables[0].1);
        let settings: Vec<_> = filters.variables[1..]
            .chunks_exact(2)
            .map(|it| format!("{}={}", text(&it[0].1), text(&it[1].1)))
            .collect();
        assert_eq!(count, settings.len().to_string());
        settings
    }

    fn off(name: &str) -> Vec<String> {
        let part = |(part, off): &(&str, &str)| format!("filter.{name}{part}={off}");
        PARTS.iter().map(part).collect()
    }

    #[test]
    fn whose_filter_it_is() {
        let (_dir, real) = temp_dir();
        let (own, repo) = (real.join("gitconfig"), real.join("shop"));
        let config = repo.join(".git/config");
        fs::create_dir_all(repo.join(".git")).expect("create");
        fs::write(&own, "").expect("write");
        fs::write(repo.join("dotfile"), "").expect("write");
        let linked = real.join("linked");
        symlink(repo.join("dotfile"), &linked).expect("link");
        let places = [repo.clone()];
        let read = |settings: &[(&str, &Path, &str)]| {
            Filters::read(&listed(settings), &places).expect("reads")
        };

        let nothing = read(&[
            ("global", &own, "filter.lfs.clean\ngit-lfs clean -- %f"),
            ("system", &own, "filter.lfs.process\ngit-lfs filter-process"),
            ("local", &config, "core.bare\nfalse"),
            ("local", &config, "filter.clean\nnot one"),
            ("local", &config, "filter.x.other\nnot one"),
        ]);
        assert_eq!(given(&nothing), [""; 0]);
        assert!(!nothing.are_off);

        for scope in ["local", "worktree", "command", "submodule", "unknown", ""] {
            for part in ["clean", "smudge", "process", "required"] {
                let setting = format!("filter.a=b.c.{part}\nevil");
                let found = read(&[(scope, &own, &setting)]);
                assert_eq!(given(&found), off("a=b.c"), "{scope} {part}");
                assert!(found.are_off);
            }
        }
        // The user's file, but it is one of the repository.
        for file in [&repo.join("dotfile"), &linked, &real.join("gone")] {
            let found = read(&[("global", file, "filter.x.clean\nevil")]);
            assert_eq!(given(&found), off("x"), "{}", file.display());
        }
        let found = read(&[
            ("local", &config, "filter..clean\nevil"),
            ("local", &config, "filter.X Y.clean"),
        ]);
        assert_eq!(given(&found), [off(""), off("X Y")].concat());
    }

    #[test]
    fn the_settings_that_come_with_git() {
        let whose = |scope: &str, file: &str| {
            let answer = listed(&[(scope, Path::new(file), "credential.helper\nx")]);
            let all = super::listed(&answer, &["/repo".into()]).expect("reads");
            all[0].of
        };
        // One that only the system can write.
        assert_eq!(whose("unknown", "/etc/hosts"), Whose::Users);
        assert_eq!(whose("local", "/etc/hosts"), Whose::Repositorys);
        assert_eq!(whose("unknown", "/nowhere/gitconfig"), Whose::Repositorys);
        let (_dir, real) = temp_dir();
        let own = real.join("gitconfig");
        fs::write(&own, "").expect("write");
        let own = own.to_str().expect("text");
        assert_eq!(whose("unknown", own), Whose::Repositorys);
        assert_eq!(whose("global", own), Whose::Users);
        assert_eq!(whose("command", own), Whose::Commands);
    }

    #[test]
    fn the_users_filter_wins() {
        let (_dir, real) = temp_dir();
        let own = real.join("gitconfig");
        fs::write(&own, "").expect("write");
        let config = real.join("shop/.git/config");
        let read = |settings: &[(&str, &Path, &str)]| {
            Filters::read(&listed(settings), &[real.join("shop")]).expect("reads")
        };
        let evil = ("local", &*config, "filter.lfs.clean\nevil");
        let found = read(&[
            ("global", &own, "filter.lfs.clean\nold"),
            ("global", &own, "filter.lfs.clean\ngit-lfs clean"),
            ("global", &own, "filter.lfs.process\ngit-lfs process"),
            ("global", &own, "filter.lfs.required"),
            evil,
        ]);
        assert_eq!(
            given(&found),
            [
                "filter.lfs.clean=git-lfs clean",
                "filter.lfs.smudge=",
                "filter.lfs.process=git-lfs process",
                "filter.lfs.required=true",
            ]
        );
        assert!(!found.are_off);
        // Git would not look at `clean` once there is a `process`, however empty.
        let own = ("global", &*own, "filter.lfs.clean\ngit-lfs clean");
        let found = read(&[own, evil]);
        assert_eq!(given(&found), off("lfs"));
        assert!(found.are_off);
    }

    #[test]
    fn what_is_refused() {
        let code = |answer: &[u8]| Filters::read(answer, &[]).expect_err("refused").code;
        let file = Path::new("/x");
        let hook = listed(&[("local", file, "hook.odd one.command\nevil")]);
        assert_eq!(code(&hook), "repository_has_config_hooks");
        let hook = listed(&[("global", file, "hook.x.event\npost-checkout")]);
        assert_eq!(code(&hook), "repository_has_config_hooks");
        assert_eq!(code(b""), "repository_unreadable");
        assert_eq!(code(b"local\0file:/x\0"), "repository_unreadable");
        assert_eq!(code(b"local\0file:/x\0a.b\nc"), "repository_unreadable");
        let names: Vec<_> = (0..=MOST)
            .map(|it| format!("filter.{it}.clean\nx"))
            .collect();
        let many: Vec<_> = names.iter().map(|it| ("local", file, &**it)).collect();
        assert_eq!(code(&listed(&many)), "repository_too_large");
    }
}
