//! What stays of what agents have read: how much it was, and for as long as the
//! message is there also which files and which lines. Never what is in them.
//!
//! It is written down in the transaction before the request that takes it along,
//! so it says what was sent and not what somebody meant to send. The paths are a
//! text of the message, and go when that is purged. The rest stays, because it
//! goes on to matter that something was read: [`was_read`] is asked by whoever
//! has to be careful with what was written afterwards.

use std::collections::HashSet;

use goober_protocol::reading::{FileRead, FilesRead, LinesRead, ReplyReading};
use goober_store::{ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_text::visible;
use serde::{Deserialize, Serialize};

use crate::services::chat::Place;
use crate::services::workspace::Rows;

/// Something that an agent was given.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(in crate::services::chat) struct Seen {
    /// The folder of the project, by its name.
    pub repository: String,
    pub path: String,
    pub what: What,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::services::chat) enum What {
    /// The names in it.
    Folder,
    Lines {
        from: u32,
        to: u32,
    },
}

/// What one reply has seen by now.
#[derive(Default)]
pub(in crate::services::chat) struct Reads {
    files: HashSet<(String, String)>,
    folders: HashSet<(String, String)>,
}

impl Reads {
    /// These go out now. None when there are none: then the agent only learned
    /// that it can't have something.
    pub(in crate::services::chat) fn send(&mut self, seen: Vec<Seen>) -> Option<Sent> {
        if seen.is_empty() {
            return None;
        }
        for it in &seen {
            let place = (it.repository.clone(), it.path.clone());
            match it.what {
                What::Folder => self.folders.insert(place),
                What::Lines { .. } => self.files.insert(place),
            };
        }
        let number = |all: &HashSet<_>| i64::try_from(all.len()).unwrap_or(i64::MAX);
        Some(Sent {
            files: number(&self.files),
            folders: number(&self.folders),
            seen,
        })
    }

    /// How many different files that is together with these.
    pub(in crate::services::chat) fn files_with(&self, more: &[Seen]) -> usize {
        let more = more.iter().filter(|it| it.what != What::Folder);
        let more = more.map(|it| (it.repository.clone(), it.path.clone()));
        let more: HashSet<_> = more.filter(|it| !self.files.contains(it)).collect();
        self.files.len() + more.len()
    }
}

/// What goes out with one request.
pub(in crate::services::chat) struct Sent {
    /// With everything before it in the same reply.
    files: i64,
    folders: i64,
    seen: Vec<Seen>,
}

impl Sent {
    /// `event` is one about the message, with where it belongs.
    pub(in crate::services::chat) fn store(
        self,
        tx: &mut WriteTx<'_>,
        event: NewEvent,
        message: &Id,
        burst: &Id,
    ) -> Result<(), StoreError> {
        // Writing these types into memory cannot fail.
        let what = serde_json::to_string(&self.seen).unwrap_or_default();
        let what = tx.text(ContentKind::PATH, what);
        let row = RowChange::insert(
            "message_read",
            [("message_id", message.into()), ("created_seq", Value::SEQ)],
            [
                ("burst_id", burst.into()),
                ("files", self.files.into()),
                ("folders", self.folders.into()),
                ("what_content_id", (&what).into()),
            ],
        );
        let event = event
            .data("files", self.files)
            .data("folders", self.folders)
            .row(row);
        tx.append(event).map(drop)
    }
}

/// Columns of a message `m`: how often its agent looked at something for it, and
/// at how many files and folders.
pub(in crate::services::chat) const READING: &str = "
    (SELECT json_array(count(*), max(r.files), max(r.folders)) FROM message_read AS r
     WHERE r.message_id = m.id)";

/// What [`READING`] says. None when that is nothing.
pub(in crate::services::chat) fn reading(found: &str) -> Option<ReplyReading> {
    let (rounds, files, folders) = serde_json::from_str(found).ok()?;
    // Without any the other two are null.
    let (files, folders): (Option<u32>, Option<u32>) = (files, folders);
    Some(ReplyReading {
        rounds,
        files: files?,
        folders: folders?,
    })
}

/// Whether a message `m` was written after files were read in the same burst, by
/// its agent or by one before it. What was read later changes nothing about it.
pub(in crate::services::chat) const AFTER_READING: &str = "
    (m.author = 'agent' AND EXISTS (SELECT 1 FROM message_read AS r
     WHERE r.burst_id = m.burst_id AND (r.message_id = m.id OR r.created_seq < m.created_seq)))";

/// What was written after something may have been read.
#[derive(Debug, Clone, Copy)]
pub(in crate::services) enum Written<'a> {
    /// In this message of an agent. Agents answer each other in a burst, so all
    /// of it before that counts. A new message of the user begins a new one.
    In(&'a Id),
    /// By somebody who has read all of this conversation: what is in it by now,
    /// what it begins with and what came back into it.
    From(&'a Place),
}

/// Whether files of the user were read before that, by any agent. Also after the
/// messages are purged. This is the one place that answers it.
pub(in crate::services) fn was_read(
    db: &impl Rows,
    written: Written<'_>,
) -> Result<bool, StoreError> {
    let found = match written {
        Written::In(message) => db.one(
            &format!("SELECT {AFTER_READING} FROM message AS m WHERE m.id = ?1"),
            [message.as_str()],
            |row| row.get(0),
        )?,
        Written::From(place) => db.one(
            IN_A_CONVERSATION,
            (
                place.session.as_str(),
                place.thread.as_ref().map(Id::as_str),
            ),
            |row| row.get(0),
        )?,
    };
    Ok(found.unwrap_or(false))
}

/// The line itself, those it branched from up to there, and each thread that a
/// message in one of them came out of, with what that began with. Every step
/// goes to something older, so it ends.
const IN_A_CONVERSATION: &str = "
    WITH RECURSIVE line (session_id, thread_id, up_to) AS (
      SELECT ?1, ?2, 9223372036854775807
      UNION
      SELECT t.session_id, t.parent_thread_id, coalesce(fork.placed_seq, 0)
        FROM line CROSS JOIN thread AS t ON t.id = line.thread_id
          LEFT JOIN message AS fork ON fork.id = t.fork_message_id
      UNION
      SELECT t.session_id, t.id, m.placed_seq
        FROM line CROSS JOIN message AS m
            ON m.session_id = line.session_id AND m.thread_id IS line.thread_id
              AND m.placed_seq <= line.up_to
          CROSS JOIN thread AS t ON t.id = m.source_thread_id
    )
    SELECT EXISTS (
      SELECT 1 FROM line CROSS JOIN message AS m
          ON m.session_id = line.session_id AND m.thread_id IS line.thread_id
            AND m.placed_seq <= line.up_to
        CROSS JOIN message_read AS r ON r.message_id = m.id)";

/// Which files and lines went out for a message. None when there is no such
/// message.
pub(super) fn files_read(db: &impl Rows, message: &Id) -> Result<Option<FilesRead>, StoreError> {
    let purged = "SELECT purged FROM message WHERE id = ?1";
    let Some(purged) = db.one(purged, [message.as_str()], |row| row.get::<_, bool>(0))? else {
        return Ok(None);
    };
    let rounds = db.rows(
        "SELECT c.body FROM message_read AS r JOIN content AS c ON c.id = r.what_content_id
         WHERE r.message_id = ?1 ORDER BY r.created_seq",
        [message.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let mut read = Vec::new();
    for round in rounds {
        for seen in serde_json::from_str::<Vec<Seen>>(&round).unwrap_or_default() {
            add(&mut read, seen);
        }
    }
    Ok(Some(FilesRead { read, purged }))
}

/// To the file if it is there already, so that each is there once.
fn add(all: &mut Vec<FileRead>, seen: Seen) {
    let shown = |text: &str| visible(text, "").into_owned();
    let new = FileRead {
        repository: shown(&seen.repository),
        path: shown(&seen.path),
        is_folder: seen.what == What::Folder,
        lines: Vec::new(),
    };
    let is_it = |it: &FileRead| {
        (&it.repository, &it.path, it.is_folder) == (&new.repository, &new.path, new.is_folder)
    };
    let at = all.iter().position(is_it).unwrap_or_else(|| {
        all.push(new);
        all.len() - 1
    });
    if let What::Lines { from, to } = seen.what {
        all[at].lines.push(LinesRead { from, to });
        all[at].lines = joined(std::mem::take(&mut all[at].lines));
    }
}

/// In order, and as one where they touch.
fn joined(mut lines: Vec<LinesRead>) -> Vec<LinesRead> {
    lines.sort_by_key(|it| (it.from, it.to));
    let mut joined: Vec<LinesRead> = Vec::new();
    for next in lines {
        match joined.last_mut() {
            Some(last) if next.from <= last.to.saturating_add(1) => last.to = last.to.max(next.to),
            _ => joined.push(next),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(path: &str, from: u32, to: u32) -> Seen {
        Seen {
            repository: "app".to_owned(),
            path: path.to_owned(),
            what: What::Lines { from, to },
        }
    }

    #[test]
    fn a_file_is_counted_and_listed_once() {
        let folder = Seen {
            what: What::Folder,
            ..lines("src", 0, 0)
        };
        let mut reads = Reads::default();
        assert!(reads.send(Vec::new()).is_none());
        let first = vec![folder.clone(), lines("a.rs", 1, 300), lines("b.rs", 5, 9)];
        let first = reads.send(first).expect("something");
        assert_eq!((first.files, first.folders), (2, 1));
        let second = vec![lines("a.rs", 301, 400), lines("a.rs", 900, 950), folder];
        let second = reads.send(second).expect("something");
        assert_eq!((second.files, second.folders), (2, 1));

        let mut all = Vec::new();
        for seen in first.seen.into_iter().chain(second.seen) {
            add(&mut all, seen);
        }
        let found: Vec<_> = all
            .iter()
            .map(|it| {
                let lines: Vec<_> = it.lines.iter().map(|it| (it.from, it.to)).collect();
                (it.path.as_str(), it.is_folder, lines)
            })
            .collect();
        let wanted = [
            ("src", true, vec![]),
            ("a.rs", false, vec![(1, 400), (900, 950)]),
            ("b.rs", false, vec![(5, 9)]),
        ];
        assert_eq!(found, wanted);
    }

    #[test]
    fn nothing_read_is_nothing_to_show() {
        assert_eq!(reading("[0,null,null]"), None);
        let some = reading("[3,4,0]").expect("read something");
        assert_eq!((some.rounds, some.files, some.folders), (3, 4, 0));
    }
}
