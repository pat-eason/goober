//! Deleting what a channel was called and for.
//!
//! That is the end of the channel. The row stays, because projects are in it
//! and a project has to be somewhere, but it has no name left to be listed
//! under. So it has to be out of the lists before, no open project may be in
//! it, and it stays out of them.
//!
//! Its projects keep their own names, and their sessions keep what was said.
//! Both can repeat the name of the channel, and both are counted.

use goober_protocol::workspace::{
    ChannelKept, ChannelPurge, ChatChannel, Kept, StoredText, TextPurge, Versioned,
};
use goober_store::{Actor, Id, NewEvent, RowChange, Value, WriteTx};

use super::purge::{every_text, ids, kept, outcome};
use super::rows::versioned;
use super::{Rows, Workspace, WorkspaceError, channels};

impl Workspace {
    /// Only for an archived channel without an open project. Doing it again is
    /// fine, and tells whether an earlier purge has finished by now.
    pub async fn purge_channel(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<ChannelPurge>, WorkspaceError> {
        let done = self.write(move |tx| purge(tx, actor, &id)).await?;
        let TextPurge {
            finished,
            blocked_by,
        } = outcome(done.purge);
        let Versioned { seq, value: kept } = done.value;
        Ok(Versioned {
            seq,
            value: ChannelPurge {
                finished,
                blocked_by,
                kept,
            },
        })
    }
}

/// Refuse a channel that was purged, for something that would bring it back.
pub(super) fn check_not_purged(channel: &ChatChannel) -> Result<(), WorkspaceError> {
    if channel.name == StoredText::Purged {
        return Err(WorkspaceError::refused(
            "channel_purged",
            "this channel was purged, and that cannot be undone",
        ));
    }
    Ok(())
}

fn purge(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    text_id: &str,
) -> Result<Versioned<ChannelKept>, WorkspaceError> {
    let (channel, now) = channels::find(tx, text_id)?;
    if !now.archived {
        return Err(WorkspaceError::refused(
            "channel_not_archived",
            "only an archived channel can be purged",
        ));
    }
    // Once it is purged, asking how far that is has to work whatever happened
    // to its projects since.
    if now.name != StoredText::Purged {
        let open = "SELECT 1 FROM project WHERE channel_id = ?1 AND state = 'open' LIMIT 1";
        let open = tx.one(open, [channel.as_str()], |row| row.get::<_, i64>(0))?;
        if open.is_some() {
            return Err(WorkspaceError::refused(
                "channel_in_use",
                "an open project is in this channel; close it or move it first",
            ));
        }
    }

    let mut texts = every_text(tx, "channel", channel.as_str(), "name_content_id")?;
    let purposes = every_text(tx, "channel", channel.as_str(), "purpose_content_id")?;
    texts.extend(purposes);
    if !texts.is_empty() {
        let row = RowChange::update(
            "channel",
            [("id", (&channel).into())],
            [("updated_seq", Value::SEQ)],
        );
        tx.append(NewEvent::new(actor, "channel.purged", "channel", &channel).row(row))?;
    }
    tx.purge(actor, &texts)?;
    let kept = kept_in(tx, &channel)?;
    versioned(tx, kept)
}

/// What is left of the projects that are in the channel now.
fn kept_in(tx: &WriteTx<'_>, channel: &Id) -> Result<ChannelKept, WorkspaceError> {
    let projects = "SELECT id FROM project WHERE channel_id = ?1";
    let mut said = Kept::default();
    for project in ids(tx, projects, channel.as_str())? {
        let its = kept(tx, &project)?;
        said.titles += its.titles;
        said.messages += its.messages;
        said.briefs += its.briefs;
    }
    let named = tx.one(
        "SELECT count(*) FROM project AS p JOIN content AS c ON c.id = p.name_content_id
         WHERE p.channel_id = ?1",
        [channel.as_str()],
        |row| row.get::<_, i64>(0),
    )?;
    Ok(ChannelKept {
        projects: named.unwrap_or(0).unsigned_abs(),
        said,
    })
}
