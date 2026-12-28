//! What came out of threads, read back for the conversation it came to.
//!
//! A recap is the text of its message. A thread that came back as a whole has no
//! copy anywhere: its message says nothing itself, and what it stands for is
//! read from the thread each time. The thread is over, so that is the same each
//! time, and deleting a message in the thread deletes it here.
//!
//! What the header says is in the event that ended the thread, as numbers and
//! ids. So nothing that happens later, such as a new title, changes what agents
//! were shown.

use std::collections::HashMap;

use goober_chat::context::{Body, Speaker};
use goober_chat::decision::Decision;
use goober_chat::thread_merge::{Content, Line, Merge, Quoted};
use goober_protocol::thread_merge::{MergeMode, MergeNotice};
use goober_protocol::workspace::StoredText;
use goober_store::{Id, StoreError};
use serde_json::json;

use super::history::{Place, speaker};
use super::names::Names;
use super::told;
use crate::services::workspace::{Rows, text};

/// Which messages `m` of a thread come back when it does as a whole: what the
/// agents were shown of it, without the app's own notes, which were about the
/// thread and not part of it.
macro_rules! of_the_thread {
    () => {
        "m.placed_seq IS NOT NULL AND m.body_content_id IS NOT NULL AND m.note IS NULL
           AND m.state <> 'streaming'"
    };
}

/// What thread `?2` of session `?1` would bring back as a whole: how many
/// messages it has itself, how many there are with those inside of them, and how
/// many bytes all of these say. One that tells of a decision has no text of its
/// own. It says about 800 bytes, and never many more.
const SIZE: &str = concat!(
    "WITH RECURSIVE inside (session_id, thread_id, own) AS (
       SELECT ?1, ?2, 1
       UNION ALL
       SELECT t.session_id, t.id, 0
         FROM inside AS i CROSS JOIN message AS m
             ON m.session_id = i.session_id AND m.thread_id = i.thread_id
           JOIN thread AS t ON t.id = m.source_thread_id
         WHERE m.kind = 'merge' AND t.merge_mode = 'full' AND m.purged = 0
     )
     SELECT count(*) FILTER (WHERE i.own), count(*),
       coalesce(sum(octet_length(c.body) + iif(m.kind = 'decision', 800, 0)), 0)
     FROM inside AS i CROSS JOIN message AS m
         ON m.session_id = i.session_id AND m.thread_id = i.thread_id
       LEFT JOIN content AS c ON c.id = m.body_content_id
     WHERE ",
    of_the_thread!()
);

/// How much a thread would bring back as a whole.
#[derive(Default)]
pub(in crate::services) struct Size {
    /// Its own messages.
    pub messages: u32,
    /// About how many tokens it all is.
    pub tokens: u64,
}

pub(in crate::services) fn size(db: &impl Rows, line: &Place) -> Result<Size, StoreError> {
    let thread = line.thread.as_ref().map(Id::as_str);
    let size = db.one(SIZE, (line.session.as_str(), thread), |row| {
        let (all, bytes) = (row.get::<_, i64>(1)?, row.get::<_, i64>(2)?);
        Ok(Size {
            messages: row.get(0)?,
            // As for a request: three bytes make a token, and there is something
            // around each message.
            tokens: bytes.unsigned_abs() / 3 + all.unsigned_abs() * 16,
        })
    })?;
    Ok(size.unwrap_or_default())
}

/// Everything in the threads that the messages `?1` stand for, and in those
/// that had come back to these as a whole, at any depth.
const INSIDE: &str = concat!(
    "WITH RECURSIVE inside (merge_id, session_id, thread_id, up_to) AS (
       SELECT m.id, t.session_id, t.id, m.placed_seq
         FROM json_each(?1) AS j JOIN message AS m ON m.id = j.value
           JOIN thread AS t ON t.id = m.source_thread_id
         WHERE m.kind = 'merge' AND t.merge_mode = 'full' AND m.purged = 0
       UNION ALL
       SELECT m.id, t.session_id, t.id, m.placed_seq
         FROM inside AS i CROSS JOIN message AS m
             ON m.session_id = i.session_id AND m.thread_id = i.thread_id
               AND m.placed_seq < i.up_to
           JOIN thread AS t ON t.id = m.source_thread_id
         WHERE m.kind = 'merge' AND t.merge_mode = 'full' AND m.purged = 0
     )
     SELECT i.merge_id, m.id, m.author, m.agent_id, m.created_seq, c.body, m.kind
     FROM inside AS i CROSS JOIN message AS m
         ON m.session_id = i.session_id AND m.thread_id = i.thread_id
           AND m.placed_seq < i.up_to
       LEFT JOIN content AS c ON c.id = m.body_content_id
     WHERE ",
    of_the_thread!(),
    " ORDER BY m.placed_seq, m.created_seq"
);

/// What the event says that ended the thread, for each of the messages `?1`.
const FACTS: &str = "
    SELECT m.id, m.source_thread_id, e.data ->> 'mode', e.data ->> 'header_version',
      e.data ->> 'from_number', e.data ->> 'into_number', e.data ->> 'rerouted',
      e.data ->> 'fork_number', e.data ->> 'messages', e.data ->> 'title_content_id', t.body,
      f.author, f.agent_id, f.created_seq, m.purged, b.body
    FROM json_each(?1) AS j JOIN message AS m ON m.id = j.value
      JOIN (SELECT seq, payload -> '$.data' AS data FROM events) AS e ON e.seq = m.created_seq
      JOIN thread AS s ON s.id = m.source_thread_id
      LEFT JOIN message AS f ON f.id = s.fork_message_id
      LEFT JOIN content AS t ON t.id = e.data ->> 'title_content_id'
      LEFT JOIN content AS b ON b.id = m.body_content_id
    WHERE e.data ->> 'header_version' IS NOT NULL";

/// A message that came out of a thread.
pub(super) struct Found {
    pub merge: Merge,
    thread: String,
    mode: MergeMode,
    title: Option<StoredText>,
    messages: u32,
}

impl Found {
    pub(super) fn notice(self) -> MergeNotice {
        MergeNotice {
            thread_id: self.thread,
            mode: self.mode,
            notice: self.merge.header(),
            title: self.title,
            messages: self.messages,
        }
    }
}

struct Facts {
    thread: String,
    mode: MergeMode,
    version: u32,
    from: Line,
    landed: Option<Line>,
    at: Option<(u64, Speaker)>,
    title: Option<StoredText>,
    messages: u32,
    body: Body,
}

struct Inside {
    id: String,
    speaker: Speaker,
    body: Body,
    is_merge: bool,
    /// What the user decided, for a message that tells of it.
    decided: Option<Decision>,
}

/// Which kinds of messages an agent is shown, which messages those are, and how many
/// are not among them.
pub(super) struct Kinds<'a> {
    /// None for all that there are.
    pub only: Option<&'a [&'a str]>,
    pub left_out: usize,
    /// The ids of those that it is shown.
    pub taken: Vec<String>,
}

impl Kinds<'_> {
    pub(super) fn takes(&mut self, kind: &str, id: &str) -> bool {
        let is_one = self.only.is_none_or(|only| only.contains(&kind));
        match is_one {
            true => self.taken.push(id.to_owned()),
            false => self.left_out += 1,
        }
        is_one
    }
}

/// What these messages are, by their ids. With `whole` also what is in the
/// threads they stand for, as far as that is of its kinds. A few queries, however
/// many there are and however deep they go. A message that is missing in the
/// answer did not come out of a thread.
pub(super) fn read(
    db: &impl Rows,
    names: &Names,
    ids: &[String],
    whole: Option<&mut Kinds<'_>>,
) -> Result<HashMap<String, Found>, StoreError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut inside: HashMap<String, Vec<Inside>> = HashMap::new();
    let mut all: Vec<String> = ids.to_vec();
    if let Some(kinds) = whole {
        let mut rows = db.rows(INSIDE, [json!(ids).to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?;
        rows.retain(|row| kinds.takes(&row.6, &row.1));
        let tell = rows.iter().filter(|row| row.6 == told::KIND);
        let tell: Vec<_> = tell.map(|row| row.1.clone()).collect();
        let mut told = told::read(db, &tell)?;
        for (merge, id, author, agent, seq, body, kind) in rows {
            let is_merge = kind == "merge";
            if is_merge {
                all.push(id.clone());
            }
            inside.entry(merge).or_default().push(Inside {
                decided: told.remove(&id).map(|it| it.decision),
                id,
                speaker: speaker(names, &author, agent.as_deref(), seq)?,
                body: body.map_or(Body::Purged, Body::Text),
                is_merge,
            });
        }
    }
    let mut facts = facts(db, names, &all)?;
    let mut found = HashMap::new();
    for id in ids {
        let Some(it) = facts.get(id) else { continue };
        let (thread, mode) = (it.thread.clone(), it.mode);
        let (title, messages) = (it.title.clone(), it.messages);
        if let Some(merge) = put_together(id, &mut facts, &mut inside) {
            let it = Found {
                merge,
                thread,
                mode,
                title,
                messages,
            };
            found.insert(id.clone(), it);
        }
    }
    Ok(found)
}

/// Calls itself for a thread that came back to a thread, so no deeper than
/// threads can be.
fn put_together(
    id: &str,
    facts: &mut HashMap<String, Facts>,
    inside: &mut HashMap<String, Vec<Inside>>,
) -> Option<Merge> {
    let it = facts.remove(id)?;
    let content = match (it.mode, &it.body) {
        (MergeMode::Handoff, _) => Content::Note(it.body),
        // Taken out of the conversation. The thread still has its messages.
        (MergeMode::Recap, _) | (MergeMode::Full, Body::Purged) => Content::Recap(it.body),
        (MergeMode::Full, Body::Text(_)) => {
            let messages = inside.remove(id).unwrap_or_default().into_iter();
            let quoted = messages.map(|message| {
                let merge = match message.is_merge {
                    true => put_together(&message.id, facts, inside),
                    false => None,
                };
                match (merge, message.decided) {
                    (Some(merge), _) => Quoted::Merge(merge),
                    (None, Some(decided)) => Quoted::Decision(decided),
                    (None, None) => Quoted::Message {
                        speaker: message.speaker,
                        body: message.body,
                    },
                }
            });
            Content::Full(quoted.collect())
        }
    };
    Some(Merge {
        version: it.version,
        from: it.from,
        at: it.at,
        landed: it.landed,
        title: it.title.map(|title| match title {
            StoredText::Text(title) => Body::Text(title),
            StoredText::Purged => Body::Purged,
        }),
        content,
    })
}

fn facts(
    db: &impl Rows,
    names: &Names,
    ids: &[String],
) -> Result<HashMap<String, Facts>, StoreError> {
    let rows = db.rows(FACTS, [json!(ids).to_string()], |row| {
        let number = |column| {
            let number = row.get::<_, Option<i64>>(column)?;
            Ok::<_, rusqlite::Error>(number.map(i64::unsigned_abs))
        };
        Ok((
            (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
            row.get::<_, String>(2)?,
            [number(3)?, number(4)?, number(5)?, number(7)?, number(8)?],
            row.get::<_, bool>(6)?,
            text(row, 9, 10)?,
            row.get::<_, Option<String>>(11)?,
            (
                row.get::<_, Option<String>>(12)?,
                row.get::<_, Option<i64>>(13)?,
            ),
            row.get::<_, Option<String>>(15)?,
        ))
    })?;
    let line = |number: Option<u64>| number.map_or(Line::Main, Line::Thread);
    let count = |number: Option<u64>| {
        let number = number.unwrap_or_default();
        u32::try_from(number).unwrap_or(u32::MAX)
    };
    let mut facts = HashMap::new();
    for ((id, thread), mode, numbers, rerouted, title, author, (agent, seq), body) in rows {
        let [version, from, into, fork, messages] = numbers;
        // A later Goober can have a mode that is not known here.
        let Some(mode) = MergeMode::from_name(&mode) else {
            continue;
        };
        let author = author.zip(seq);
        let author = author.map(|(author, seq)| speaker(names, &author, agent.as_deref(), seq));
        let it = Facts {
            thread,
            mode,
            version: count(version),
            from: line(from),
            landed: rerouted.then(|| line(into)),
            at: fork.zip(author.transpose()?),
            title,
            messages: count(messages),
            body: body.map_or(Body::Purged, Body::Text),
        };
        facts.insert(id, it);
    }
    Ok(facts)
}

/// The messages among these that may have come out of a thread.
pub(super) fn may_be_merge(kind: &str) -> bool {
    matches!(kind, "merge" | "handoff")
}

/// The number of a thread in its session, from 1 on. Threads are never removed
/// and later ones come after, so it never changes.
pub(in crate::services) fn number(db: &impl Rows, thread: &Id) -> Result<i64, StoreError> {
    let number = db.one(
        "SELECT count(*) FROM thread AS t JOIN thread AS o ON o.session_id = t.session_id
           AND o.created_seq <= t.created_seq
         WHERE t.id = ?1",
        [thread.as_str()],
        |row| row.get(0),
    )?;
    Ok(number.unwrap_or(0))
}
