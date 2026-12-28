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
//! - **It is quick**, because a project can have tens of thousands of files.
//!   Several are looked through at the same time. Each is asked first whether it
//!   can have the text at all, and only then are its keys taken out. Neither
//!   changes what is found, or its order.
//! - **It ends.** There is a limit for files and for bytes, and before each file
//!   whoever waits says whether to go on.
//! - It is a text and no pattern, so none can be made that takes forever.

use std::collections::{HashMap, HashSet, VecDeque};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;

use rustix::fs::Dir;

use crate::agents::{AgentText, ForAgents};
use crate::error::Refused;
use crate::keys::{beside_masks, looks_like_key};
use crate::limits::{NAMES, QUERY, SEARCHED_BYTES, SEARCHED_FILES};
use crate::list::{Kind, below};
use crate::open::{Root, parts};
use crate::secrets::{kept_from_agents, may_hold_secrets};

/// A text that can be looked for. Capitals do not matter.
#[derive(Clone, PartialEq, Eq)]
pub struct Query {
    /// In small letters.
    text: String,
    /// The part of it that a file itself has to have, see [`beside_masks`].
    beside: String,
}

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
        let text = text.to_lowercase();
        let beside = beside_masks(&text).to_owned();
        Ok(Self { text, beside })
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

    /// For somebody who is asked before such a file is shown, see
    /// [`may_hold_secrets`]. Agents have a shorter list.
    pub fn without_marked(mut self) -> Self {
        let all = self.paths.len();
        self.paths.retain(|path| !may_hold_secrets(path));
        self.left_out += all - self.paths.len();
        self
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

/// How much one search looks through.
#[derive(Clone, Copy)]
struct Room {
    files: usize,
    bytes: u64,
}

const ROOM: Room = Room {
    files: SEARCHED_FILES,
    bytes: SEARCHED_BYTES,
};

/// How many files are looked through at the same time. Most of the time goes by
/// while the drive gets one, and it can get several at once.
const AT_ONCE: usize = 4;

/// How many files are taken at a time, by one of those who look.
const TOGETHER: usize = 64;

/// What there is in the files that were taken at a time.
#[derive(Default)]
struct Part {
    /// Those that were opened.
    files: Vec<Looked>,
    /// Why these are not all of them.
    ended: Option<Ended>,
}

struct Looked {
    folder: String,
    matches: Vec<Match>,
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
        goes_on: &(dyn Fn() -> bool + Sync),
    ) -> Searched {
        self.search_within(ROOM, files, query, most, goes_on)
    }

    fn search_within(
        &self,
        room: Room,
        files: &AgentFiles,
        query: &Query,
        most: Most,
        goes_on: &(dyn Fn() -> bool + Sync),
    ) -> Searched {
        let parts: Vec<_> = files.paths.chunks(TOGETHER).collect();
        let (next, bytes) = (AtomicUsize::new(0), AtomicU64::new(0));
        let is_over = AtomicBool::new(false);
        let goes_on = || !is_over.load(Ordering::Relaxed) && goes_on();
        let has_room = |size| bytes.fetch_add(size, Ordering::Relaxed) + size <= room.bytes;
        let work = |found: Sender<(usize, Part)>| {
            let mut here = None;
            loop {
                let place = next.fetch_add(1, Ordering::Relaxed);
                let Some(paths) = parts.get(place) else {
                    return;
                };
                let part = self.look_through(&mut here, paths, query, most, &has_room, &goes_on);
                let is_last = part.ended.is_some();
                if found.send((place, part)).is_err() || is_last {
                    return;
                }
            }
        };
        let work = &work;
        thread::scope(|threads| {
            let (send, found) = channel();
            for _ in 0..AT_ONCE.min(parts.len()) {
                let send = send.clone();
                threads.spawn(move || work(send));
            }
            drop(send);
            let searched = in_order(found, files.truncated, room, most);
            is_over.store(true, Ordering::Relaxed);
            searched
        })
    }

    /// Look through some of the files. `has_room` takes the bytes that reading one
    /// needs, and says whether they were there.
    fn look_through(
        &self,
        here: &mut Option<Here>,
        paths: &[String],
        query: &Query,
        most: Most,
        has_room: &dyn Fn(u64) -> bool,
        goes_on: &dyn Fn() -> bool,
    ) -> Part {
        let mut part = Part::default();
        let mut found = 0;
        for path in paths {
            // With more than are given it ends here for all of them.
            if found > most.matches {
                break;
            }
            if !goes_on() {
                part.ended = Some(Ended::Stopped);
                break;
            }
            // Not a file any more, a link, or in a repository of its own.
            let Some(file) = self.next_for_agents(here, path) else {
                continue;
            };
            let (size, is_text) = file.is_worth_reading();
            if !has_room(size) {
                part.ended = Some(Ended::Bytes);
                break;
            }
            let folder = split(&file.path).0.to_owned();
            let matches = match is_text {
                true => look_in(file, query, most),
                false => Vec::new(),
            };
            found += matches.len();
            part.files.push(Looked { folder, matches });
        }
        part
    }

    /// The files in a folder and in those below it, for one that is in no
    /// repository. Those near the top come first. `path` is empty for all.
    pub fn files_for_agents(
        &self,
        path: &str,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<AgentFiles, Refused> {
        self.files_within(ROOM, path, goes_on)
    }

    fn files_within(
        &self,
        room: Room,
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
            let listing = match self.list_for_agents_up_to(room.files, &folder) {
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
            if found.paths.len() > room.files {
                found.paths.truncate(room.files);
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

/// Put together what is found, in the order of the files and not in the one in
/// which it comes. Where something was not looked through, it ends, whatever was
/// found after that: so all that is up to the last folder was looked through.
fn in_order(
    parts: impl IntoIterator<Item = (usize, Part)>,
    is_cut: bool,
    room: Room,
    most: Most,
) -> Searched {
    let mut searched = Searched {
        matches: Vec::new(),
        files: 0,
        last: None,
        ended: match is_cut {
            true => Ended::Files,
            false => Ended::AtTheEnd,
        },
    };
    let mut early = HashMap::new();
    let mut next = 0;
    for (place, part) in parts {
        early.insert(place, part);
        while let Some(part) = early.remove(&next) {
            next += 1;
            if let Some(ended) = searched.add(part, room, most) {
                searched.ended = ended;
                return searched;
            }
        }
    }
    searched
}

impl Searched {
    /// Add what comes next. Says why it ends there, if it does.
    fn add(&mut self, part: Part, room: Room, most: Most) -> Option<Ended> {
        for file in part.files {
            if self.files == room.files {
                return Some(Ended::Files);
            }
            self.files += 1;
            self.last = Some(file.folder);
            for found in file.matches {
                if self.matches.len() == most.matches {
                    return Some(Ended::Matches);
                }
                self.matches.push(found);
            }
        }
        part.ended
    }
}

/// The lines of a file that have the text, and no more than one above the most.
/// None for a file that cannot be read, which is no reason to give up.
fn look_in(file: ForAgents, query: &Query, most: Most) -> Vec<Match> {
    let path = file.path.clone();
    let Ok(Ok(raw)) = file.raw() else {
        return Vec::new();
    };
    // Taking the keys out is most of the work, and few files have the text.
    if !raw.can_have(&query.beside) {
        return Vec::new();
    }
    let AgentText::Text { text, .. } = raw.given() else {
        return Vec::new();
    };
    let low = text.to_lowercase();
    // Small letters change no line break.
    let lines = text.lines().zip(low.lines()).enumerate();
    let found = lines.filter_map(|(index, (line, low))| {
        let at = low.find(&query.text)?;
        let all = line.chars().count();
        // A little of what comes before it says what it is about.
        let before = low[..at].chars().count().saturating_sub(most.line / 4);
        let start = before.min(all.saturating_sub(most.line));
        Some(Match {
            path: path.clone(),
            line: index + 1,
            text: line.chars().skip(start).take(most.line).collect(),
            cut_before: start > 0,
            cut_after: start + most.line < all,
        })
    });
    found.take(most.matches + 1).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;
    use crate::limits::{ENTRIES, FILE_BYTES};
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

    /// The text is looked for in the file first, and only then in what an agent
    /// gets of it. Nobody can tell by what is found.
    #[test]
    fn the_first_look_misses_nothing() {
        let key = format!("ghp_{}", "aB3d".repeat(9));
        let begin = format!("-----BEGIN {}-----", "PRIVATE KEY");
        let files = [
            (
                "a.ts",
                format!("const it: Promise<{key}>\nlet a = [{key}, {key}]\n"),
            ),
            (
                "b.ts",
                "const it: Promise<Left>\nlooks like it\n".to_owned(),
            ),
            // The signs for kelvin and for an I with a dot.
            ("c.md", "20 \u{212a}elvin, D\u{130}V\n".to_owned()),
            (
                "d.md",
                format!(
                    "\u{39f}\u{394}\u{39f}\u{3a3}{key}\n\u{39f}\u{394}\u{39f}\u{3a3} \u{c9}t\u{e9}{key}\n"
                ),
            ),
            (
                "e.json",
                "{\"password\": \"hunter2hunter2hunter2\"}\n".to_owned(),
            ),
            ("f.txt", format!("elvin\n{begin}\n{}", "Ab3/".repeat(16))),
        ];
        let files: Vec<_> = files.iter().map(|(path, text)| (*path, &**text)).collect();
        let scene = Scene::new(&files);
        let paths: Vec<_> = files.iter().map(|(path, _)| *path).collect();
        let given = |path: &str| {
            let file = scene.root.open_for_agents(path).expect("opens");
            match file.text().expect("reads") {
                AgentText::Text { text, .. } => text,
                _ => String::new(),
            }
        };
        for (query, is_there) in [
            ("promise<", true),
            ("Promise<<left out", true),
            ("<", true),
            (">", true),
            (">, <", true),
            ("key>]", true),
            ("[<left out: looks like a key>, ", true),
            ("looks like", true),
            ("like it", true),
            ("KEY", true),
            ("kelvin", true),
            ("20 k", true),
            ("elvin", true),
            ("i", true),
            ("i\u{307}v", true),
            ("div", false),
            // The one at the end of a word, and the other one.
            ("\u{3bf}\u{3b4}\u{3bf}\u{3c2}", true),
            ("\u{3bf}\u{3b4}\u{3bf}\u{3c3}", false),
            ("\u{c9}T\u{c9}<", true),
            ("password\": \"<", true),
            // With a part of a key.
            ("\u{e9}t\u{e9}g", false),
            ("hunter2", false),
            ("ghp_", false),
            ("ab3d", false),
        ] {
            let low = query.to_lowercase();
            let mut wanted = Vec::new();
            for path in &paths {
                for (index, line) in given(path).lines().enumerate() {
                    if line.to_lowercase().contains(&low) {
                        wanted.push(at(path, index + 1));
                    }
                }
            }
            assert_eq!(scene.find(&paths, query), wanted, "{query}");
            assert_eq!(!wanted.is_empty(), is_there, "{query}");
        }
    }

    /// Several files are looked through at once, and nobody can tell by what is
    /// found.
    #[test]
    fn found_in_the_order_of_the_files() {
        let scene = Scene::new(&[]);
        let paths = (0..TOGETHER * 5).map(|it| format!("{}/{it:04}", it / 100));
        let paths: Vec<_> = paths.collect();
        for (index, path) in paths.iter().enumerate() {
            let text = if index % 40 == 7 { "one\n" } else { "two\n" };
            write(&scene.real.join(path), text);
        }
        let wanted: Vec<_> = paths.iter().skip(7).step_by(40).collect();
        let files = AgentFiles::of(paths.clone());
        for _ in 0..5 {
            let found = scene.search(&files, "one");
            let these: Vec<_> = found.matches.iter().map(|it| &it.path).collect();
            assert_eq!(these, wanted);
            assert_eq!((found.files, found.ended), (paths.len(), Ended::AtTheEnd));
        }
        // It ends where there is one more than is given.
        let many = scene.search(&files, "two");
        assert_eq!((many.matches.len(), many.files), (50, 53));
        assert_eq!(many.ended, Ended::Matches);
        let fifty = scene.search(&AgentFiles::of(paths[8..=58].to_vec()), "two");
        assert_eq!((fifty.matches.len(), fifty.ended), (50, Ended::AtTheEnd));
    }

    #[test]
    fn what_comes_early_waits() {
        let room = Room { files: 5, bytes: 0 };
        let part = |folder: &str, files: usize, ended: Option<Ended>| Part {
            files: (0..files)
                .map(|it| Looked {
                    folder: folder.to_owned(),
                    matches: vec![Match {
                        path: format!("{folder}/{it}"),
                        line: 1,
                        text: String::new(),
                        cut_before: false,
                        cut_after: false,
                    }],
                })
                .collect(),
            ended,
        };
        let of = |parts: Vec<(usize, Part)>, matches: usize| {
            let most = Most { matches, line: 1 };
            let found = in_order(parts, false, room, most);
            let paths = found.matches.into_iter().map(|it| it.path);
            let last = found.last.unwrap_or_default();
            (
                paths.collect::<Vec<_>>().join(" "),
                found.files,
                last,
                found.ended,
            )
        };
        let wanted = |paths: &str, files: usize, last: &str, ended: Ended| {
            (paths.to_owned(), files, last.to_owned(), ended)
        };
        let parts = || {
            vec![
                (2, part("c", 1, None)),
                (0, part("a", 2, None)),
                (1, part("b", 1, None)),
            ]
        };
        assert_eq!(
            of(parts(), 9),
            wanted("a/0 a/1 b/0 c/0", 4, "c", Ended::AtTheEnd)
        );
        assert_eq!(
            of(parts(), 3),
            wanted("a/0 a/1 b/0", 4, "c", Ended::Matches)
        );
        // What comes after something that was not looked through is not given.
        for ended in [Ended::Stopped, Ended::Bytes] {
            let mut parts = parts();
            parts[2].1.ended = Some(ended);
            assert_eq!(of(parts, 9), wanted("a/0 a/1 b/0", 3, "b", ended));
        }
        let many = vec![(1, part("b", 3, None)), (0, part("a", 3, None))];
        let first = "a/0 a/1 a/2 b/0 b/1";
        assert_eq!(of(many, 9), wanted(first, 5, "b", Ended::Files));
    }

    #[test]
    fn search_ends() {
        let scene = Scene::new(&[]);
        let paths = (0..TOGETHER * 6).map(|it| format!("{}/{it:04}", it / 100));
        let paths: Vec<_> = paths.collect();
        for path in &paths {
            write(&scene.real.join(path), "a\n");
        }
        let files = AgentFiles::of(paths.clone());
        let query = Query::new("b").expect("can be looked for");
        let up_to = |files_: usize, bytes: u64, goes_on: &(dyn Fn() -> bool + Sync)| {
            let room = Room {
                files: files_,
                bytes,
            };
            scene
                .root
                .search_within(room, &files, &query, MOST, goes_on)
        };
        let all = paths.len();
        let bytes = 2 * all as u64;
        let whole = up_to(all, bytes, &|| true);
        assert_eq!((whole.files, whole.ended), (all, Ended::AtTheEnd));
        let some = up_to(210, bytes, &|| true);
        assert_eq!((some.files, some.ended), (210, Ended::Files));
        assert_eq!(some.last.as_deref(), Some("2"));

        // Whoever waits is asked before each file, and how far that is depends on
        // who was faster.
        let asked = AtomicUsize::new(0);
        let some = up_to(all, bytes, &|| asked.fetch_add(1, Ordering::Relaxed) < 200);
        assert_eq!(some.ended, Ended::Stopped);
        assert!(some.files <= 200, "{}", some.files);
        assert!(asked.into_inner() <= 200 + AT_ONCE);
        let some = up_to(all, 2 * 200, &|| true);
        assert_eq!(some.ended, Ended::Bytes);
        assert!(some.files <= 200, "{}", some.files);
        let none = up_to(all, bytes, &|| false);
        assert_eq!(
            (none.files, none.last, none.ended),
            (0, None, Ended::Stopped)
        );
    }

    #[test]
    fn large_files_use_up_the_room() {
        let scene = Scene::new(&[]);
        let most = usize::try_from(FILE_BYTES).expect("fits");
        let text = vec![b'a'; most];
        let mut paths: Vec<_> = (1..=4).map(|it| it.to_string()).collect();
        for path in &paths {
            write(&scene.real.join(path), &text);
        }
        // This costs nothing, because its size says what it is.
        write(&scene.real.join("00"), vec![b'a'; most + 1]);
        paths.push("00".to_owned());
        let query = Query::new("nowhere").expect("can be looked for");
        let room = Room {
            files: 100,
            bytes: 3 * FILE_BYTES,
        };
        let files = AgentFiles::of(paths);
        let found = scene
            .root
            .search_within(room, &files, &query, MOST, &|| true);
        assert_eq!((found.files, found.ended), (1 + 3, Ended::Bytes));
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

        for it in 0..10 {
            write(&scene.real.join(format!("many/{it}")), "one\n");
        }
        let up_to = |files: usize| {
            let room = Room { files, bytes: 0 };
            let found = scene.root.files_within(room, "", &|| true);
            found.expect("lists")
        };
        let all = up_to(13);
        assert_eq!((all.paths.len(), all.truncated), (13, false));
        let some = up_to(12);
        assert_eq!((&*some.paths, some.truncated), (&all.paths[..12], true));
        assert_eq!(scene.search(&some, "nowhere").ended, Ended::Files);
    }

    /// More than a folder has when somebody looks into it.
    #[test]
    fn a_large_folder_without_git() {
        let scene = Scene::new(&[]);
        for it in 0..=ENTRIES {
            write(&scene.real.join(it.to_string()), "");
        }
        let all = scene.root.files_for_agents("", &|| true).expect("lists");
        assert_eq!((all.paths.len(), all.truncated), (ENTRIES + 1, false));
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
