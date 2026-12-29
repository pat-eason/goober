//! Finding and reading skills: instructions that somebody has written down for
//! coding tools, one file for each.
//!
//! They are in a few folders, and [`PLACES`] is the whole list of those. In a
//! project they come with its files. In the home folder they are among other
//! things of the same tools, which are none of Goober's business. So:
//!
//! - **Only these folders are listed, and only the files of skills in them are
//!   opened.** What is beside them is neither opened nor listed. Whoever asks for a
//!   skill says a [`Place`] and a name, and never a path: that is made here.
//!   Everything that is opened or listed goes through [`Shelves`].
//! - **A project's skill is read as an agent's file is**, see [`crate::agents`]: no
//!   link is followed, so none leads out of the folder.
//! - **A skill of the user's own can be behind a link**, because people keep their
//!   settings in another folder and link to them. What the link leads to still has
//!   to be an ordinary file with the same name, and to be outside of what the tools
//!   keep for themselves. The same holds for a whole place that is a link, see [`Home`].
//! - **It is text and nothing else.** A few lines at its start say what it is for.
//!   Whatever else is written there has no effect here.

use std::collections::HashSet;
use std::fs::{canonicalize, symlink_metadata};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::io::pread;

use crate::agents::{AgentText, ForAgents};
use crate::error::Refused;
use crate::keys::without_keys;
use crate::limits::{NAMES, SKILL_BYTES, SKILL_DEPTH, SKILL_FOLDERS, SKILL_HEAD, SKILL_NAME};
use crate::list::{Entry, Kind, entries_of};
use crate::open::{Root, open_file, open_folder};
use crate::read::is_binary;
use crate::secrets::kept_from_agents;

mod about;

pub use about::{About, apart};

/// The file that a folder with a skill has.
const FILE: &str = "SKILL.md";
/// What a file with a command ends with.
const END: &str = ".md";
/// Between the folders of a command and its name, as the tools have it.
const BETWEEN: char = ':';

/// Where skills are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    ClaudeSkills,
    ClaudeCommands,
    AgentsSkills,
    CodexSkills,
    CodexPrompts,
}

/// How a place has its skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A folder for each, with [`FILE`] in it.
    Folders,
    /// A file for each, and folders with more of them.
    Tree,
    /// A file for each.
    Files,
}

struct Shelf {
    place: Place,
    folder: &'static str,
    shape: Shape,
    /// Otherwise only the home folder has it.
    in_projects: bool,
}

/// All there is. Nothing else in the home folder is opened or listed.
const PLACES: [Shelf; 5] = [
    Shelf {
        place: Place::ClaudeSkills,
        folder: ".claude/skills",
        shape: Shape::Folders,
        in_projects: true,
    },
    Shelf {
        place: Place::ClaudeCommands,
        folder: ".claude/commands",
        shape: Shape::Tree,
        in_projects: true,
    },
    Shelf {
        place: Place::AgentsSkills,
        folder: ".agents/skills",
        shape: Shape::Folders,
        in_projects: true,
    },
    Shelf {
        place: Place::CodexSkills,
        folder: ".codex/skills",
        shape: Shape::Folders,
        in_projects: true,
    },
    Shelf {
        place: Place::CodexPrompts,
        folder: ".codex/prompts",
        shape: Shape::Files,
        in_projects: false,
    },
];

impl Place {
    /// Its folder, below that of a project or the home folder. This is for tests that
    /// write skills. What is there is opened and listed through [`Shelves`] only.
    pub fn folder(self) -> &'static str {
        let shelf = PLACES.iter().find(|it| it.place == self);
        shelf.expect("every place is in the list").folder
    }
}

/// What the tools keep for themselves, but for the places in it. No link of a
/// skill or of a place may lead there.
const THEIRS: [&str; 3] = [".claude", ".codex", ".agents"];

/// One skill, as a list has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub place: Place,
    pub name: String,
    pub about: About,
    /// How long its file is. One with more than [`SKILL_BYTES`] can't be used.
    pub bytes: u64,
}

/// What there is on some shelves.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Skills {
    /// By their names, and those with the same one in the order of the places.
    pub skills: Vec<Skill>,
    /// Those that can't be read or can't be named: a link in a project, a file
    /// that is no text, or a name with a blank in it.
    pub left_out: usize,
    /// There are more, and nobody has looked at those.
    pub truncated: bool,
}

/// The text of a skill, without what looks like a key.
#[derive(Debug, PartialEq, Eq)]
pub struct SkillText {
    pub text: String,
    /// How many keys were taken out of it.
    pub keys: usize,
}

/// Why there is no text. Says nothing about the skill but this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSkill {
    NotFound,
    TooLarge,
    /// Another encoding, or no text at all.
    NotText,
    /// It holds a private key, or is called like something that does.
    Kept,
    /// A link that leads nowhere good, a pipe, or a file that nobody may read.
    Unreadable,
}

impl NoSkill {
    /// Stable machine-readable code.
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "skill_not_found",
            Self::TooLarge => "skill_too_large",
            Self::NotText => "skill_not_text",
            Self::Kept => "skill_holds_key",
            Self::Unreadable => "skill_not_readable",
        }
    }

    /// For people.
    pub fn message(self) -> &'static str {
        match self {
            Self::NotFound => "there is no such skill any more",
            Self::TooLarge => "this skill is too long to go with a message",
            Self::NotText => "the file of this skill is not text",
            Self::Kept => "the file of this skill holds a private key",
            Self::Unreadable => "the file of this skill can't be read",
        }
    }
}

impl From<Refused> for NoSkill {
    fn from(why: Refused) -> Self {
        match why {
            Refused::NotFound | Refused::NotAFolder | Refused::Path => Self::NotFound,
            Refused::Kept => Self::Kept,
            _ => Self::Unreadable,
        }
    }
}

/// Everything with skills on it, of one project folder or of the user.
#[derive(Debug)]
pub struct Shelves<'a> {
    of: Of<'a>,
}

#[derive(Debug)]
enum Of<'a> {
    Project(&'a Root),
    User(Home),
}

impl<'a> Shelves<'a> {
    /// Those in the folder of a project.
    pub fn of_project(folder: &'a Root) -> Self {
        Self {
            of: Of::Project(folder),
        }
    }

    /// The user's own, in this home folder.
    pub fn of_user(home: &Path) -> Self {
        Self {
            of: Of::User(Home::new(home)),
        }
    }

    /// What there is. Of each skill only the start is read, and `most` is how many
    /// files that may be. What was used is taken from it.
    pub fn list(&self, most: &mut usize) -> Skills {
        let mut look = Look {
            shelves: self,
            most,
            folders: SKILL_FOLDERS,
            seen: HashSet::new(),
            found: Skills::default(),
        };
        for shelf in self.shelves() {
            look.at(shelf);
        }
        let mut found = look.found;
        found.skills.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    /// The text of one skill.
    pub fn read(&self, place: Place, name: &str) -> Result<SkillText, NoSkill> {
        let shelf = self.shelves().find(|it| it.place == place);
        let path = shelf.and_then(|it| path_of(it, name));
        let file = self.open(&path.ok_or(NoSkill::NotFound)?)?;
        match file.text_up_to(SKILL_BYTES)? {
            // One that is only for the tools themselves is in no list either.
            AgentText::Text { text, .. } if !About::of(&text).is_offered => Err(NoSkill::NotFound),
            AgentText::Text { text, keys } => Ok(SkillText { text, keys }),
            AgentText::Kept => Err(NoSkill::Kept),
            AgentText::TooLarge => Err(NoSkill::TooLarge),
            AgentText::Binary | AgentText::NotUtf8 => Err(NoSkill::NotText),
            AgentText::NotDownloaded => Err(NoSkill::Unreadable),
        }
    }

    fn shelves(&self) -> impl Iterator<Item = &'static Shelf> + use<> {
        let everywhere = matches!(self.of, Of::User(_));
        PLACES.iter().filter(move |it| everywhere || it.in_projects)
    }

    /// The only way in which this opens a file.
    fn open(&self, path: &str) -> Result<ForAgents, Refused> {
        #[cfg(test)]
        tests::touched(path);
        match &self.of {
            Of::Project(root) => root.open_for_agents(path),
            Of::User(home) => home.open(path),
        }
    }

    /// The only way in which this lists a folder. None is one that there isn't.
    fn entries(&self, path: &str) -> Result<Option<Listed>, Refused> {
        #[cfg(test)]
        tests::touched(path);
        let found = match &self.of {
            Of::Project(root) => root.list_for_agents(path).map(|it| Listed {
                truncated: it.listing.truncated,
                entries: it.listing.entries,
                unnamed: it.left_out,
            }),
            Of::User(home) => home.entries(path),
        };
        match found {
            Ok(found) => Ok(Some(found)),
            Err(Refused::NotFound | Refused::NotAFolder) => Ok(None),
            Err(why) => Err(why),
        }
    }
}

struct Listed {
    entries: Vec<Entry>,
    unnamed: usize,
    truncated: bool,
}

/// The path of a skill below the folder that it is in. None when nothing can have
/// this name.
fn path_of(shelf: &Shelf, name: &str) -> Option<String> {
    let parts: Vec<_> = name.split(BETWEEN).collect();
    let most = match shelf.shape {
        Shape::Tree => SKILL_DEPTH,
        Shape::Folders | Shape::Files => 1,
    };
    if parts.len() > most || !parts.iter().all(|it| is_name(it)) {
        return None;
    }
    let path = parts.join("/");
    Some(match shelf.shape {
        Shape::Folders => format!("{}/{path}/{FILE}", shelf.folder),
        Shape::Tree | Shape::Files => format!("{}/{path}{END}", shelf.folder),
    })
}

/// Whether this can be a part of a name. It is written in a message as one word, and
/// becomes a part of a path: so no blank, no slash, and no dot in front. A few letters
/// can't be seen, and whoever shows a name has to look for those.
fn is_name(part: &str) -> bool {
    let starts = part.starts_with(|it: char| it.is_alphanumeric() || it == '_');
    let plain = |it: char| it.is_alphanumeric() || matches!(it, '-' | '_' | '.');
    starts && part.chars().all(plain) && part.chars().nth(SKILL_NAME).is_none()
}

/// One look at everything.
struct Look<'a> {
    shelves: &'a Shelves<'a>,
    most: &'a mut usize,
    folders: usize,
    /// One file can be in two places through a link.
    seen: HashSet<(i32, u64)>,
    found: Skills,
}

impl Look<'_> {
    fn at(&mut self, shelf: &'static Shelf) {
        self.folder(shelf, &mut Vec::new());
    }

    /// `above` are the folders on the way from the place to here.
    fn folder(&mut self, shelf: &'static Shelf, above: &mut Vec<String>) {
        if self.folders == 0 {
            self.found.truncated = true;
            return;
        }
        self.folders -= 1;
        let path = std::iter::once(shelf.folder)
            .chain(above.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("/");
        let listed = match self.shelves.entries(&path) {
            Ok(Some(listed)) => listed,
            Ok(None) => return,
            Err(_) => {
                self.found.left_out += 1;
                return;
            }
        };
        self.found.left_out += listed.unnamed;
        self.found.truncated |= listed.truncated;
        for Entry { name, kind, .. } in listed.entries {
            // Other programs keep things of theirs in such folders.
            if name.starts_with('.') {
                continue;
            }
            // Where a link leads is known once it is opened.
            let can_be_folder = matches!(kind, Kind::Folder | Kind::Link);
            let file = name.strip_suffix(END).filter(|_| kind != Kind::Folder);
            match (shelf.shape, file) {
                (Shape::Folders, _) if can_be_folder => self.skill(shelf, above, &name),
                (Shape::Folders, _) => {}
                (Shape::Tree | Shape::Files, Some(name)) => self.skill(shelf, above, name),
                (Shape::Tree, None) if can_be_folder && above.len() + 1 < SKILL_DEPTH => {
                    if is_name(&name) {
                        above.push(name);
                        self.folder(shelf, above);
                        above.pop();
                    } else {
                        self.found.left_out += 1;
                    }
                }
                (Shape::Tree | Shape::Files, None) => {}
            }
        }
    }

    fn skill(&mut self, shelf: &'static Shelf, above: &[String], name: &str) {
        let name = above.iter().map(String::as_str).chain([name]);
        let name = name.collect::<Vec<_>>().join(&BETWEEN.to_string());
        let Some(path) = path_of(shelf, &name) else {
            self.found.left_out += 1;
            return;
        };
        if *self.most == 0 {
            self.found.truncated = true;
            return;
        }
        *self.most -= 1;
        let file = match self.shelves.open(&path) {
            Ok(file) => file,
            // A folder without a skill in it is no skill.
            Err(Refused::NotFound) if shelf.shape == Shape::Folders => return,
            Err(_) => {
                self.found.left_out += 1;
                return;
            }
        };
        let (id, bytes) = file.which();
        if !self.seen.insert(id) {
            return;
        }
        let Some(head) = head(&file) else {
            self.found.left_out += 1;
            return;
        };
        let about = About::of(&head);
        if about.is_offered {
            self.found.skills.push(Skill {
                place: shelf.place,
                name,
                about,
                bytes,
            });
        }
    }
}

/// The start of a file, up to the end of a line and without keys. None when it is no
/// text, or has a private key in it.
fn head(file: &ForAgents) -> Option<String> {
    let from = file.to_look_into()?;
    let mut bytes = vec![0; SKILL_HEAD];
    let mut read = 0;
    while read < bytes.len() {
        match pread(from, &mut bytes[read..], read as u64).ok()? {
            0 => break,
            more => read += more,
        }
    }
    let goes_on = read == bytes.len();
    bytes.truncate(read);
    if is_binary(&bytes) {
        return None;
    }
    let mut text = match String::from_utf8(bytes) {
        Ok(text) => text,
        // The end of what was read can be in the middle of a letter.
        Err(why) if goes_on && why.utf8_error().error_len().is_none() => {
            let good = why.utf8_error().valid_up_to();
            let mut bytes = why.into_bytes();
            bytes.truncate(good);
            String::from_utf8(bytes).ok()?
        }
        Err(_) => return None,
    };
    if goes_on {
        // Half of a key doesn't look like one.
        text.truncate(text.rfind('\n').map_or(0, |at| at + 1));
    }
    without_keys(&file.path, text).map(|(text, _)| text)
}

/// Which folder it is, whatever it is called. The drive has two names for many of
/// them: `/System/Volumes/Data/Users` is `/Users`.
type Which = (u64, u64);

/// None when there is nothing. A link is not what it leads to.
fn which(path: &Path) -> Option<Which> {
    symlink_metadata(path).ok().map(|it| (it.dev(), it.ino()))
}

/// The home folder, as far as it has skills.
///
/// A place in it can be a link, because many people keep their settings in a folder
/// of their own. It leads anywhere but to what the tools keep for themselves: not to
/// one of their folders, to something in there that is no place, or to a folder that
/// one of them is in.
#[derive(Debug)]
struct Home {
    path: PathBuf,
    /// Where [`THEIRS`] are.
    theirs: Vec<Which>,
    /// The places that are in there. One that is a link isn't.
    places: Vec<Which>,
    /// The home folder, and every folder that this or one of [`THEIRS`] is in.
    above: Vec<Which>,
}

impl Home {
    fn new(path: &Path) -> Self {
        let real = |below: &str| canonicalize(path.join(below)).ok();
        let theirs: Vec<_> = THEIRS.iter().filter_map(|it| real(it)).collect();
        let place = |it: &Shelf| {
            let (tool, name) = it.folder.split_once('/')?;
            which(&real(tool)?.join(name))
        };
        let above = theirs.iter().filter_map(|it| it.parent());
        let home = canonicalize(path).ok();
        let above = above.chain(home.as_deref()).flat_map(Path::ancestors);
        Self {
            places: PLACES.iter().filter_map(place).collect(),
            above: above.filter_map(which).collect(),
            theirs: theirs.iter().filter_map(|it| which(it)).collect(),
            path: path.to_owned(),
        }
    }

    /// Where something is once every link was followed. That can be another folder,
    /// but none of what the tools keep for themselves.
    fn real(&self, path: &str) -> Result<PathBuf, Refused> {
        let real = canonicalize(self.path.join(path)).map_err(|why| match why.kind() {
            ErrorKind::NotFound => Refused::NotFound,
            ErrorKind::NotADirectory => Refused::NotAFolder,
            _ => Refused::Unreadable,
        })?;
        let way: Option<Vec<_>> = real.ancestors().map(which).collect();
        let way = way.ok_or(Refused::Unreadable)?;
        // From the inside out: a place is in a folder of theirs, and what is in the
        // place is not theirs.
        let is_known = |it: &&Which| self.places.contains(it) || self.theirs.contains(it);
        let is_theirs = way.iter().find(is_known);
        let is_theirs = is_theirs.is_some_and(|it| !self.places.contains(it));
        let is_above = way.first().is_some_and(|it| self.above.contains(it));
        if is_theirs || is_above {
            return Err(Refused::Link);
        }
        // Also the folders on the way.
        let text = real.to_str().ok_or(Refused::Path)?;
        if kept_from_agents(text.trim_start_matches('/')) {
            return Err(Refused::Kept);
        }
        Ok(real)
    }

    fn open(&self, path: &str) -> Result<ForAgents, Refused> {
        // Nothing is read out of a folder that wouldn't be listed: the place, and what
        // is on the way from there.
        let above = path.match_indices('/').skip(1);
        for (at, _) in above {
            self.real(&path[..at])?;
        }
        let real = self.real(path)?;
        let wanted = path.rsplit('/').next().ok_or(Refused::Path)?;
        let name = real.file_name().and_then(|it| it.to_str());
        // Otherwise a link could have any file read. The drive takes other capitals
        // for the same name.
        let name = name.filter(|it| it.eq_ignore_ascii_case(wanted));
        let name = name.ok_or(Refused::Link)?;
        let root = Root::open(real.parent().ok_or(Refused::Path)?)?;
        root.check_is_here(&root.folder)?;
        let (file, stat) = open_file(&root.folder, name)?;
        Ok(ForAgents::new(path.to_owned(), root.opened(file, &stat)))
    }

    fn entries(&self, path: &str) -> Result<Listed, Refused> {
        let folder = open_folder(&self.real(path)?)?;
        Root::of(&folder)?.check_is_here(&folder)?;
        let listing = entries_of(&folder, path, crate::limits::ENTRIES, NAMES)?;
        Ok(Listed {
            entries: listing.entries,
            unnamed: listing.unnamed,
            truncated: listing.truncated,
        })
    }
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
