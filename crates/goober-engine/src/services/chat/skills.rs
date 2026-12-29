//! Skills that the user sends along with a message.
//!
//! `goober-files` knows where they are and reads them. A client says a name and
//! whose it is, never a path: the folder of a project is looked up here, and it has
//! to be one of the project that the session belongs to.
//!
//! The skill is read again when the message is sent. What was read is a second text
//! of the message, stored in the same event as the first. So history, every later
//! reply and the user all have the same words, whatever becomes of the file, and a
//! purge of the message takes them along. The event has the id of that text and
//! nothing else about it. That stays, so it is known for good that what was written
//! afterwards was written after a file was read: see `reading::kept`.
//!
//! Only `session.send_message` takes a skill, and only from the user. A slash and a
//! name in the text of anybody else is a text, and so it is in one of the user's
//! that comes without a choice. Nothing in a skill is done here: see
//! [`goober_chat::skills`].
//!
//! Nothing is kept in memory or logged: no text, no name and no path.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use goober_chat::skills::{Skill, fill, takes_words};
use goober_files::skills::{NoSkill, Place as Shelf, Shelves, apart};
use goober_files::{Refused, Root, limits};
use goober_protocol::skills::{
    ListSkills, MeasureSkill, MessageSkill, SkillEntry, SkillList, SkillPlace, SkillRef, SkillSize,
    SkillText,
};
use goober_protocol::work_layout::FolderKind;
use goober_protocol::workspace::StoredText;
use goober_store::{ContentKind, Id, WriteTx};
use goober_text::{has_hidden, visible};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use super::{Chat, ChatError, messages, send};
use crate::login::Login;
use crate::services::files::{can_be_read, find_ready};
use crate::services::work_layout::folders_of;
use crate::services::workspace::{Rows, find_project, participants};

/// How long the drive can take before the user hears that it takes too long.
const LONGEST: Duration = Duration::from_secs(10);
/// How many can wait for the drive at the same time. The places are for skills
/// alone, so a drive that doesn't answer keeps nothing else waiting.
const AT_ONCE: usize = 2;
/// How many files a list looks into for a project. The rest is for the user's own,
/// so that a project can't push those out.
const OF_PROJECT: usize = limits::SKILLS / 3 * 2;

/// The kind of text that a skill of a message is.
const KIND: ContentKind = ContentKind("skill");

/// Of a message `m`: the text that [`kept`] reads.
pub(super) const TEXT: &str = "
    (SELECT k.body FROM content AS k WHERE k.created_seq = m.created_seq AND k.kind = 'skill')";

/// Of a message `m`: the same without the skill itself, for [`shown`].
pub(super) const ABOUT: &str = "
    (SELECT json_remove(k.body, '$.text') FROM content AS k
     WHERE k.created_seq = m.created_seq AND k.kind = 'skill')";

/// Of a message `m`: whether the user sent one with it. That is so for good, also once
/// the skill was deleted.
pub(super) const HAD_ONE: &str = "
    (m.author = 'user' AND EXISTS (SELECT 1 FROM events AS k WHERE k.seq = m.created_seq
       AND json_extract(k.payload, '$.data.skill_content_id') IS NOT NULL))";

/// What is stored.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    skill: SkillRef,
    /// How long the text is.
    bytes: u64,
    text: String,
}

/// A skill that was read for a message.
#[derive(Debug)]
pub(super) struct Chosen {
    kept: Kept,
    /// It has a place for what the user writes after its name.
    filled_in: bool,
}

impl Chosen {
    /// A text for the event of the message, which has to name its id.
    pub(super) fn store(self, tx: &mut WriteTx<'_>) -> goober_store::ContentId {
        // Writing this type into memory cannot fail.
        tx.text(KIND, serde_json::to_string(&self.kept).unwrap_or_default())
    }
}

/// Whose skills can be chosen, beside the user's own.
pub(super) enum Of {
    /// The project that this session belongs to.
    Session(Id),
    Project(Option<String>),
}

/// What [`TEXT`] says, for the agents.
pub(super) fn kept(found: &str) -> Option<Skill> {
    let kept: Kept = serde_json::from_str(found).ok()?;
    Some(Skill {
        name: kept.skill.name,
        text: kept.text,
    })
}

/// What [`ABOUT`] says, for the user.
pub(super) fn shown(found: &str) -> Option<MessageSkill> {
    serde_json::from_str(found).ok()
}

/// Where the drive is asked for skills.
pub(super) struct Reading {
    places: Arc<Semaphore>,
    longest: Duration,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            places: Arc::new(Semaphore::new(AT_ONCE)),
            longest: LONGEST,
        }
    }
}

impl Reading {
    /// Do something that waits for the drive, and let everything else go on. Whoever
    /// waits for this can give up. The drive keeps its place until it is done.
    async fn on_drive<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, ChatError> {
        let done = async {
            let place = Arc::clone(&self.places).acquire_owned().await.ok()?;
            let job = move || {
                let _place = place;
                job()
            };
            tokio::task::spawn_blocking(job).await.ok()
        };
        let done = timeout(self.longest, done).await.map_err(|_| {
            ChatError::refused("skills_timeout", "looking for the skills took too long")
        })?;
        done.ok_or_else(|| no(NoSkill::Unreadable))
    }
}

fn no(why: NoSkill) -> ChatError {
    ChatError::refused(why.code(), why.message())
}

/// A folder of a project, for a list.
struct Folder {
    id: String,
    name: StoredText,
    path: String,
}

/// The folders of a project that can be looked at now. Those of builds are not among
/// them.
fn folders(db: &impl Rows, project: &Id) -> Result<Vec<Folder>, ChatError> {
    let all = folders_of(db, project.as_str())?.into_iter();
    let of_project = all.filter(|it| it.kind == FolderKind::Project && can_be_read(&it.state));
    let with_path = of_project.filter_map(|it| match it.path {
        StoredText::Text(path) => Some(Folder {
            id: it.id,
            name: it.name,
            path,
        }),
        StoredText::Purged => None,
    });
    Ok(with_path.collect())
}

/// Everything there is, with those of the project first.
fn list(folders: Vec<Folder>, home: &Path) -> SkillList {
    let is_one_of_several = folders.len() > 1;
    let mut list = SkillList {
        skills: Vec::new(),
        left_out: 0,
        truncated: false,
    };
    let mut most = OF_PROJECT;
    let rest = limits::SKILLS - OF_PROJECT;
    for folder in folders {
        // Without the folder there are no skills in it.
        if let Ok(root) = Root::open(Path::new(&folder.path)) {
            let of = Some(folder.id.as_str());
            let named = is_one_of_several.then_some(&folder.name);
            add(&mut list, &Shelves::of_project(&root), &mut most, of, named);
        }
    }
    most += rest;
    add(&mut list, &Shelves::of_user(home), &mut most, None, None);
    list
}

fn add(
    list: &mut SkillList,
    shelves: &Shelves<'_>,
    most: &mut usize,
    folder_id: Option<&str>,
    folder: Option<&StoredText>,
) {
    let found = shelves.list(most);
    let plain = |text: String| visible(&text, "").into_owned();
    // Whoever reads a name has to see all of it, or two could look the same.
    let (unseen, skills): (Vec<_>, Vec<_>) = found
        .skills
        .into_iter()
        .partition(|it| has_hidden(&it.name));
    let left_out = found.left_out + unseen.len();
    list.left_out += u32::try_from(left_out).unwrap_or(u32::MAX);
    list.truncated |= found.truncated;
    list.skills.extend(skills.into_iter().map(|it| SkillEntry {
        skill: SkillRef {
            name: it.name,
            place: place(it.place),
            folder_id: folder_id.map(str::to_owned),
        },
        folder: folder.cloned(),
        description: it.about.description.map(plain),
        hint: it.about.hint.map(plain),
        bytes: it.bytes,
    }));
}

fn place(shelf: Shelf) -> SkillPlace {
    match shelf {
        Shelf::ClaudeSkills => SkillPlace::ClaudeSkills,
        Shelf::ClaudeCommands => SkillPlace::ClaudeCommands,
        Shelf::AgentsSkills => SkillPlace::AgentsSkills,
        Shelf::CodexSkills => SkillPlace::CodexSkills,
        Shelf::CodexPrompts => SkillPlace::CodexPrompts,
    }
}

fn shelf(place: SkillPlace) -> Shelf {
    match place {
        SkillPlace::ClaudeSkills => Shelf::ClaudeSkills,
        SkillPlace::ClaudeCommands => Shelf::ClaudeCommands,
        SkillPlace::AgentsSkills => Shelf::AgentsSkills,
        SkillPlace::CodexSkills => Shelf::CodexSkills,
        SkillPlace::CodexPrompts => Shelf::CodexPrompts,
    }
}

/// What the user wrote behind the name of the skill. None when the text doesn't
/// begin with it.
fn arguments<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let rest = text.trim_start().strip_prefix('/')?.strip_prefix(name)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then_some(rest)
}

/// The text for the agents. `of` is a folder of the project, or None for the user's
/// own.
fn read(chosen: SkillRef, of: Option<&str>, text: &str) -> Result<Chosen, NoSkill> {
    // In no list either.
    if has_hidden(&chosen.name) {
        return Err(NoSkill::NotFound);
    }
    let shelf = shelf(chosen.place);
    let given = arguments(text, &chosen.name).unwrap_or_default();
    let found = match of {
        Some(path) => {
            let root = Root::open(Path::new(path)).map_err(|why: Refused| NoSkill::from(why))?;
            Shelves::of_project(&root).read(shelf, &chosen.name)?
        }
        None => Shelves::of_user(Login::current().home()).read(shelf, &chosen.name)?,
    };
    // The first word has the number 1 in Codex, and 0 in the others.
    let first = usize::from(chosen.place == SkillPlace::CodexPrompts);
    // What the user wrote belongs into the instructions, not into the settings
    // before them.
    let (_, body) = apart(&found.text);
    let settings = &found.text[..found.text.len() - body.len()];
    // What nobody would see in the file is written out, as when an agent reads it.
    let [settings, body] = [settings, body].map(|it| visible(it, "\n\t\r"));
    let most = limits::SKILL_FILLED.saturating_sub(settings.len());
    let filled = fill(&body, given, first, most).ok_or(NoSkill::TooLarge)?;
    let text = format!("{settings}{filled}");
    Ok(Chosen {
        kept: Kept {
            skill: chosen,
            bytes: text.len() as u64,
            text,
        },
        filled_in: takes_words(&body),
    })
}

impl Chat {
    /// The skills of a project and the user's own. The drive is looked at now, and
    /// nothing of it is kept.
    pub async fn skills(&self, params: ListSkills) -> Result<SkillList, ChatError> {
        let folders = match params.project_id {
            Some(project) => {
                self.read(move |r| folders(r, &find_project(r, &project)?.0))
                    .await?
            }
            None => Vec::new(),
        };
        let reading = &self.inner.skills;
        let list = reading.on_drive(move || list(folders, Login::current().home()));
        list.await
    }

    /// How long the text would be that goes with a message, so that the user knows it
    /// before they send it. It is made in the same way, and nothing of it is kept.
    pub async fn measure_skill(&self, params: MeasureSkill) -> Result<SkillSize, ChatError> {
        let of = Of::Project(params.project_id);
        let read = self.skill_for(of, params.text, params.skill).await?;
        Ok(SkillSize {
            bytes: read.kept.bytes,
            filled_in: read.filled_in,
        })
    }

    /// Read the skill that the user chose for a message.
    pub(super) async fn skill_for(
        &self,
        of: Of,
        text: String,
        chosen: SkillRef,
    ) -> Result<Chosen, ChatError> {
        if arguments(&text, &chosen.name).is_none() {
            return Err(ChatError::refused(
                "skill_not_in_message",
                "skill: the text has to begin with a slash and its name",
            ));
        }
        let path = match chosen.folder_id.clone() {
            Some(folder) => {
                let wanted = folder.clone();
                let is_there = self.read(move |r| {
                    let project = match of {
                        Of::Session(session) => {
                            let all = participants(r, &session)?;
                            all.ok_or_else(send::no_session)?.project
                        }
                        Of::Project(Some(project)) => find_project(r, &project)?.0,
                        Of::Project(None) => return Ok(false),
                    };
                    let folders = folders_of(r, project.as_str())?;
                    let is_it = |it: &goober_protocol::work_layout::ProjectFolder| {
                        it.kind == FolderKind::Project && it.id == wanted
                    };
                    Ok(folders.iter().any(is_it))
                });
                if !is_there.await? {
                    return Err(no(NoSkill::NotFound));
                }
                let found = find_ready(&self.inner.database, &folder).await?;
                Some(found.path)
            }
            None => None,
        };
        let reading = &self.inner.skills;
        let read = reading.on_drive(move || read(chosen, path.as_deref(), &text));
        read.await?.map_err(no)
    }

    /// The skill that went with a message, as the agents got it.
    pub async fn message_skill(&self, id: String) -> Result<SkillText, ChatError> {
        self.read(move |r| {
            let id = Id::parse(&id).map_err(|_| messages::no_message())?;
            let sql = format!("SELECT {TEXT} FROM message AS m WHERE m.id = ?1");
            let found = r.one(&sql, [id.as_str()], |row| row.get::<_, Option<String>>(0))?;
            let found = found.ok_or_else(messages::no_message)?;
            let kept = found.and_then(|it| serde_json::from_str::<Kept>(&it).ok());
            let kept = kept.ok_or_else(|| {
                ChatError::refused(
                    "message_without_skill",
                    "this message has no skill, or it was deleted with it",
                )
            })?;
            Ok(SkillText {
                skill: kept.skill,
                text: kept.text,
            })
        })
        .await
    }
}

#[cfg(test)]
#[path = "skills_tests.rs"]
mod tests;
