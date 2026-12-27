//! Looking for a text in the files of a folder, for an agent.
//!
//! Which files there are is said by whoever asks: git has a list of those that it
//! does not ignore. Without git, [`Root::files_for_agents`] finds them. Each file
//! is opened as when an agent asks for it by name, so what no agent gets is not
//! looked through either.
//!
//! - **It is no way to ask about what is left out.** The text is looked for in
//!   what an agent would get of a file, so a key is found by nobody who has a
//!   part of it. How many files are left out by their names is counted before
//!   anything is looked for.
//! - **It ends.** There is a limit for files and for bytes, and before each file
//!   whoever waits says whether to go on.
//! - It is a text and no pattern, so none can be made that takes forever.

use std::collections::{HashSet, VecDeque};
use std::os::fd::OwnedFd;

use rustix::fs::Dir;

use crate::agents::{AgentText, ForAgents};
use crate::error::Refused;
use crate::keys::looks_like_key;
use crate::limits::{NAMES, QUERY, SEARCHED_BYTES, SEARCHED_FILES};
use crate::list::{Kind, below};
use crate::open::{Root, parts};
use crate::secrets::kept_from_agents;

/// A text that can be looked for. Capitals do not matter.
#[derive(Clone, PartialEq, Eq)]
pub struct Query(String);

/// Why a text is not looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoQuery {
    Empty,
    /// It has more than [`QUERY`] characters.
    TooLong,
    /// Lines are looked at one by one, so nothing would be found.
    SeveralLines,
    /// None is in what is looked through, and none belongs in a question.
    LooksLikeKey,
}

impl Query {
    pub fn new(text: &str) -> Result<Self, NoQuery> {
        if text.trim().is_empty() {
            return Err(NoQuery::Empty);
        }
        if text.chars().count() > QUERY {
            return Err(NoQuery::TooLong);
        }
        if looks_like_key(text) {
            return Err(NoQuery::LooksLikeKey);
        }
        if text.contains(['\n', '\r']) {
            return Err(NoQuery::SeveralLines);
        }
        Ok(Self(text.to_lowercase()))
    }
}

/// The files that there are to look through.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AgentFiles {
    /// Those of one folder stand together.
    pub paths: Vec<String>,
    /// How many are left out before anything is opened: by their names, and other
    /// repositories. A folder that is not looked into counts as one.
    pub left_out: usize,
    /// There are more files than these.
    pub truncated: bool,
}

impl AgentFiles {
    /// Those out of git's list that agents can get. In there a path with a slash
    /// at its end is another repository.
    pub fn of(mut paths: Vec<String>) -> Self {
        paths.sort_unstable_by(|a, b| split(a).cmp(&split(b)));
        paths.dedup();
        let all = paths.len();
        paths.retain(|path| !path.ends_with('/') && !kept_from_agents(path));
        Self {
            left_out: all - paths.len(),
            paths,
            truncated: false,
        }
    }
}

/// How much is given of what is found.
#[derive(Debug, Clone, Copy)]
pub struct Most {
    pub matches: usize,
    /// Characters of one line.
    pub line: usize,
}

/// A line that has the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The path that the drive has for the file.
    pub path: String,
    /// Its number, counted from 1.
    pub line: usize,
    /// The line, or the part of it around the text.
    pub text: String,
    pub cut_before: bool,
    pub cut_after: bool,
}

/// Why nothing more was looked through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// There is nothing more.
    AtTheEnd,
    /// There are more matches than are given.
    Matches,
    Files,
    Bytes,
    /// Whoever waits did not want to go on.
    Stopped,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Searched {
    pub matches: Vec<Match>,
    /// How many files were opened.
    pub files: usize,
    /// The folder of the last one of them.
    pub last: Option<String>,
    pub ended: Ended,
}

/// The folder that files are taken from, one after the other. The way there is
/// walked once and not for each of them.
struct Here {
    asked: String,
    /// None for one that agents cannot look into.
    found: Option<Folder>,
}

struct Folder {
    path: String,
    directory: Option<OwnedFd>,
    names: HashSet<String>,
}

impl Root {
    /// Look for a text in these files. `goes_on` is asked before each of them.
    pub fn search_for_agents(
        &self,
        files: &AgentFiles,
        query: &Query,
        most: Most,
        goes_on: &dyn Fn() -> bool,
    ) -> Searched {
        let mut searched = Searched {
            matches: Vec::new(),
            files: 0,
            last: None,
            ended: match files.truncated {
                true => Ended::Files,
                false => Ended::AtTheEnd,
            },
        };
        let mut here = None;
        let mut bytes = 0;
        for path in &files.paths {
            if !goes_on() {
                searched.ended = Ended::Stopped;
                break;
            }
            if searched.files == SEARCHED_FILES {
                searched.ended = Ended::Files;
                break;
            }
            // Not a file any more, a link, or in a repository of its own.
            let Some(file) = self.next_for_agents(&mut here, path) else {
                continue;
            };
            let (size, is_text) = file.is_worth_reading();
            if bytes + size > SEARCHED_BYTES {
                searched.ended = Ended::Bytes;
                break;
            }
            bytes += size;
            searched.files += 1;
            searched.last = Some(split(&file.path).0.to_owned());
            if !is_text {
                continue;
            }
            let path = file.path.clone();
            // One that cannot be read is no reason to give up.
            let Ok(AgentText::Text { text, .. }) = file.text() else {
                continue;
            };
            if !look_in(&path, &text, query, most, &mut searched.matches) {
                searched.ended = Ended::Matches;
                break;
            }
        }
        searched
    }

    /// The files in a folder and in those below it, for one that is in no
    /// repository. Those near the top come first. `path` is empty for all.
    pub fn files_for_agents(
        &self,
        path: &str,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<AgentFiles, Refused> {
        let mut found = AgentFiles::default();
        let mut folders = VecDeque::from([path.to_owned()]);
        let mut is_first = true;
        while let Some(folder) = folders.pop_front() {
            if !goes_on() {
                found.truncated = true;
                break;
            }
            let listing = match self.list_for_agents(&folder) {
                Ok(listing) => listing,
                Err(why) if is_first => return Err(why),
                // It went, or nobody may look into it.
                Err(_) => continue,
            };
            is_first = false;
            found.left_out += listing.left_out;
            found.truncated |= listing.listing.truncated;
            for entry in listing.listing.entries {
                let path = below(&listing.path, &entry.name);
                match entry.kind {
                    Kind::Folder => folders.push_back(path),
                    Kind::File => found.paths.push(path),
                    Kind::Link | Kind::Other => {}
                }
            }
            if found.paths.len() > SEARCHED_FILES {
                found.paths.truncate(SEARCHED_FILES);
                found.truncated = true;
                break;
            }
        }
        Ok(found)
    }

    /// The same as [`Root::open_for_agents`], for one file after the other.
    fn next_for_agents(&self, here: &mut Option<Here>, path: &str) -> Option<ForAgents> {
        if kept_from_agents(path) {
            return None;
        }
        let (folder, name) = split(path);
        if here.as_ref().is_none_or(|it| it.asked != folder) {
            *here = Some(Here {
                asked: folder.to_owned(),
                found: self.go_for_agents(folder).ok(),
            });
        }
        let folder = here.as_ref()?.found.as_ref()?;
        let directory = folder.directory.as_ref().unwrap_or(&self.folder);
        let is_its_name = folder.names.contains(name);
        let file = self.file_for_agents(&folder.path, directory, name, is_its_name);
        file.ok()
    }

    fn go_for_agents(&self, folder: &str) -> Result<Folder, Refused> {
        let parts = match folder {
            "" => Vec::new(),
            folder => parts(folder)?,
        };
        let (path, directory) = self.walk_for_agents(&parts)?;
        let names = Dir::read_from(directory.as_ref().unwrap_or(&self.folder))?;
        let names = names.take(NAMES).filter_map(|entry| {
            let name = entry.ok()?.file_name().to_str().ok()?.to_owned();
            Some(name)
        });
        Ok(Folder {
            names: names.collect(),
            path,
            directory,
        })
    }
}

/// The folder and the name.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Whether there was room for all that is in this file.
fn look_in(path: &str, text: &str, query: &Query, most: Most, found: &mut Vec<Match>) -> bool {
    let low = text.to_lowercase();
    if !low.contains(&query.0) {
        return true;
    }
    // Small letters change no line break.
    for (index, (line, low)) in text.lines().zip(low.lines()).enumerate() {
        let Some(at) = low.find(&query.0) else {
            continue;
        };
        if found.len() == most.matches {
            return false;
        }
        let all = line.chars().count();
        // A little of what comes before it says what it is about.
        let before = low[..at].chars().count().saturating_sub(most.line / 4);
        let start = before.min(all.saturating_sub(most.line));
        found.push(Match {
            path: path.to_owned(),
            line: index + 1,
            text: line.chars().skip(start).take(most.line).collect(),
            cut_before: start > 0,
            cut_after: start + most.line < all,
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::limits::FILE_BYTES;
    use crate::testing::{temp_dir, write};

    const MOST: Most = Most {
        matches: 50,
        line: 200,
    };

    struct Scene {
        _dir: TempDir,
        real: PathBuf,
        root: Root,
    }

    impl Scene {
        fn new(files: &[(&str, &str)]) -> Self {
            let (_dir, real) = temp_dir();
            for (path, text) in files {
                write(&real.join(path), text);
            }
            let root = Root::open(&real).expect("opens");
            Self { _dir, real, root }
        }

        fn search(&self, files: &AgentFiles, query: &str) -> Searched {
            let query = Query::new(query).expect("can be looked for");
            self.root.search_for_agents(files, &query, MOST, &|| true)
        }

        /// The paths and the lines.
        fn find(&self, paths: &[&str], query: &str) -> Vec<(String, usize)> {
            let found = self.search(&listed(paths), query).matches;
            found.into_iter().map(|it| (it.path, it.line)).collect()
        }
    }

    /// As if git had said so.
    fn listed(paths: &[&str]) -> AgentFiles {
        AgentFiles::of(paths.iter().map(|it| (*it).to_owned()).collect())
    }

    fn at(path: &str, line: usize) -> (String, usize) {
        (path.to_owned(), line)
    }

    #[test]
    fn a_text_and_no_pattern() {
        let scene = Scene::new(&[
            ("a.rs", "one\nlet It = a.b*c;\r\nit\n"),
            ("b/c.md", "stra\u{df}e \u{c9}t\u{e9}\n"),
        ]);
        let all = ["b/c.md", "a.rs", "a.rs"];
        for (query, wanted) in [
            ("IT", vec![at("a.rs", 2), at("a.rs", 3)]),
            ("a.b*C;", vec![at("a.rs", 2)]),
            ("a.*c", vec![]),
            ("\u{e9}T\u{c9}", vec![at("b/c.md", 1)]),
            ("e", vec![at("a.rs", 1), at("a.rs", 2), at("b/c.md", 1)]),
        ] {
            assert_eq!(scene.find(&all, query), wanted, "{query}");
        }
        let found = scene.search(&listed(&all), "c;");
        let it = &found.matches[0];
        assert_eq!(it.text, "let It = a.b*c;", "without the end of the line");
        assert!(!it.cut_before && !it.cut_after);
        assert_eq!((found.files, found.ended), (2, Ended::AtTheEnd));
        assert_eq!(found.last.as_deref(), Some("b"));
    }

    #[test]
    fn what_cannot_be_looked_for() {
        let key = format!("ghp_{}", "aB3d".repeat(9));
        let long = "\u{e9}".repeat(QUERY);
        assert!(Query::new(&long).is_ok(), "characters and not bytes");
        for (text, why) in [
            ("", NoQuery::Empty),
            (" \t\n", NoQuery::Empty),
            (&*format!("{long}a"), NoQuery::TooLong),
            ("a\nb", NoQuery::SeveralLines),
            ("a\rb", NoQuery::SeveralLines),
            (&*key, NoQuery::LooksLikeKey),
            (&*format!("token = {key}"), NoQuery::LooksLikeKey),
            ("db://shop:hunter22x@host", NoQuery::LooksLikeKey),
        ] {
            assert_eq!(Query::new(text).err(), Some(why), "{text}");
        }
        // About keys, and none.
        for text in ["ghp_", "password: string", "BEGIN PRIVATE KEY", "sk-"] {
            assert!(Query::new(text).is_ok(), "{text}");
        }
    }

    /// Nothing about what is left out can be found out, however often somebody
    /// asks.
    #[test]
    fn only_what_an_agent_would_get() {
        let body = "aB3d".repeat(9);
        let begin = format!("-----BEGIN {}-----", "PRIVATE KEY");
        let hidden = format!("canary\n{begin}\n{}", "Ab3/".repeat(16));
        let scene = Scene::new(&[
            ("a.ts", &format!("before\nconst it = 'ghp_{body}'\n")),
            ("b.md", "a token begins with ghp_\n"),
            ("notes.txt", &hidden),
            (".env", "canary\n"),
            ("deep/server.key", "canary\n"),
            (".ssh/config", "canary\n"),
            ("module/.git", "gitdir: elsewhere\n"),
            ("module/file", "canary\n"),
            ("binary", "canary\0"),
            ("last", "canary\n"),
        ]);
        symlink("last", scene.real.join("link")).expect("links");
        fs::write(scene.real.join("latin"), b"canary \xe9").expect("writes");
        let all = [
            "a.ts",
            "b.md",
            "notes.txt",
            ".env",
            ".ENV",
            "deep/server.key",
            ".ssh/config",
            "module",
            "module/file",
            "binary",
            "latin",
            "link",
            "gone",
            "gone/file",
            "../outside",
            "nested/",
            "last",
        ];
        assert_eq!(scene.find(&all, "canary"), [at("last", 1)]);
        assert_eq!(scene.find(&all, &body[..12]), []);
        assert_eq!(scene.find(&all, "ghp_"), [at("b.md", 1)]);
        assert_eq!(scene.find(&all, "ghp_aB"), []);
        assert_eq!(scene.find(&all, "looks like a key"), [at("a.ts", 2)]);
        let files = listed(&all);
        assert_eq!(files.left_out, 5, "by their names, and a repository");
        let some = scene.search(&files, "canary");
        let none = scene.search(&files, "nowhere");
        assert_eq!((some.files, some.last), (none.files, none.last));
    }

    /// The list can have a file under another name than the drive.
    #[test]
    fn a_file_is_searched_under_its_own_name() {
        let scene = Scene::new(&[
            ("Cafe\u{301}/Menu.txt", "coffee\n"),
            ("server.key", "coffee"),
        ]);
        let listed = ["caf\u{e9}/MENU.txt", "server.\u{212a}ey"];
        let wanted = [at("Cafe\u{301}/Menu.txt", 1)];
        assert_eq!(scene.find(&listed, "coffee"), wanted);
    }

    #[test]
    fn a_long_line_is_cut_around_the_text() {
        let long = format!("{}needle{}", "\u{e9}".repeat(1_000), "b".repeat(1_000));
        let start = format!("needle{}", "b".repeat(1_000));
        let end = format!("{}needle", "a".repeat(1_000));
        let whole = format!("needle{}", "b".repeat(194));
        let scene = Scene::new(&[("a", &[&*long, &start, &end, &whole].join("\n"))]);
        let found = scene.search(&listed(&["a"]), "NEEDLE").matches;
        let cuts = found.iter().map(|it| (it.cut_before, it.cut_after));
        assert_eq!(
            cuts.collect::<Vec<_>>(),
            [(true, true), (false, true), (true, false), (false, false)]
        );
        for it in &found {
            assert_eq!(it.text.chars().count(), 200, "{}", it.line);
            assert!(it.text.contains("needle"), "{}", it.line);
        }
        let before = found[0].text.find("needle");
        assert_eq!(before, Some(100), "50 characters of two bytes");
    }

    #[test]
    fn search_ends() {
        let scene = Scene::new(&[]);
        let paths = (0..=SEARCHED_FILES).map(|it| format!("f/{it:05}"));
        let paths: Vec<_> = paths.collect();
        for path in &paths {
            write(&scene.real.join(path), "a\n");
        }
        let files = AgentFiles::of(paths.clone());
        let none = scene.search(&files, "b");
        assert_eq!((none.files, none.ended), (SEARCHED_FILES, Ended::Files));
        assert_eq!(none.last.as_deref(), Some("f"));
        // It ends where there is one more than is given.
        let many = scene.search(&files, "a");
        assert_eq!((many.matches.len(), many.files), (50, 51));
        assert_eq!(many.ended, Ended::Matches);
        let fifty = scene.search(&AgentFiles::of(paths[..50].to_vec()), "a");
        assert_eq!((fifty.matches.len(), fifty.ended), (50, Ended::AtTheEnd));

        // Whoever waits is asked before each file.
        let asked = Cell::new(0);
        let goes_on = || {
            asked.set(asked.get() + 1);
            asked.get() <= 7
        };
        let query = Query::new("b").expect("can be looked for");
        let some = scene.root.search_for_agents(&files, &query, MOST, &goes_on);
        assert_eq!((some.files, some.ended), (7, Ended::Stopped));
        assert_eq!(asked.get(), 8);
    }

    #[test]
    fn large_files_use_up_the_room() {
        let scene = Scene::new(&[]);
        let most = usize::try_from(FILE_BYTES).expect("fits");
        let text = vec![b'a'; most];
        let mut paths: Vec<_> = (1..=10).map(|it| it.to_string()).collect();
        for path in &paths {
            write(&scene.real.join(path), &text);
        }
        // These cost nothing, or next to nothing: the start says what they are.
        write(&scene.real.join("00"), vec![b'a'; most + 1]);
        paths.push("00".to_owned());
        let found = scene.search(&AgentFiles::of(paths), "nowhere");
        // That one, and as many as are 16 MiB together.
        assert_eq!((found.files, found.ended), (1 + 8, Ended::Bytes));
        assert_eq!(found.matches, []);
    }

    /// Without git the names are gathered here, by the same rules.
    #[test]
    fn a_folder_without_git() {
        let scene = Scene::new(&[
            ("z.txt", "one\n"),
            ("a/b/c.txt", "one\n"),
            ("a/d.txt", "one\n"),
            ("a/.env", "one\n"),
            (".ssh/config", "one\n"),
            ("module/.git/config", "one\n"),
            ("module/file", "one\n"),
        ]);
        symlink("/etc", scene.real.join("link")).expect("links");
        let of = |path: &str| scene.root.files_for_agents(path, &|| true);
        let all = of("").expect("lists");
        let wanted = ["z.txt", "a/d.txt", "a/b/c.txt"];
        assert_eq!(all.paths, wanted, "from the top on");
        assert_eq!((all.left_out, all.truncated), (3, false));
        assert_eq!(scene.search(&all, "one").matches.len(), 3);
        assert_eq!(of("a/b").expect("lists").paths, ["a/b/c.txt"]);
        assert_eq!(of("module"), Err(Refused::Nested));
        assert_eq!(of("gone"), Err(Refused::NotFound));
        let stopped = scene.root.files_for_agents("", &|| false);
        let stopped = stopped.expect("lists");
        assert_eq!((stopped.paths.len(), stopped.truncated), (0, true));

        for it in 0..SEARCHED_FILES {
            write(&scene.real.join(format!("many/{it}")), "one\n");
        }
        let many = of("").expect("lists");
        assert_eq!((many.paths.len(), many.truncated), (SEARCHED_FILES, true));
        assert_eq!(scene.search(&many, "nowhere").ended, Ended::Files);
    }

    #[test]
    fn a_folder_or_a_file_to_look_in() {
        let scene = Scene::new(&[
            ("Src/main.rs", "one\n"),
            (".ssh/config", "one\n"),
            ("server.key", "one\n"),
            ("module/.git/config", "one\n"),
            ("module/file", "one\n"),
        ]);
        let of = |path: &str| scene.root.find_for_agents(path);
        assert_eq!(of(""), Ok((String::new(), Kind::Folder)));
        assert_eq!(of("src"), Ok(("Src".to_owned(), Kind::Folder)));
        let file = Ok(("Src/main.rs".to_owned(), Kind::File));
        assert_eq!(of("SRC/MAIN.rs"), file);
        for (path, why) in [
            (".ssh", Refused::Kept),
            ("server.key", Refused::Kept),
            ("module", Refused::Nested),
            ("module/file", Refused::Nested),
            ("Src/main.rs/x", Refused::NotAFolder),
            ("gone", Refused::NotFound),
            ("..", Refused::Path),
            (".git", Refused::Git),
        ] {
            assert_eq!(of(path), Err(why), "{path}");
        }
    }
}
