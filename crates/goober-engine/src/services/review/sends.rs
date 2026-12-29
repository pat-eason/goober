//! Sends in the database: what waits, what has gone, and what becomes of the
//! comments in it.
//!
//! A send and its comments always change in one transaction. So a comment is never
//! on its way in a send that is not there, and never a draft in one that has gone.

use goober_protocol::review::{ReviewReason, ReviewSend, ReviewSource, ReviewVia};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx,
};

use crate::services::agents::TURNS;
use crate::services::decisions;
use crate::services::tasks::Kickoffs;
use crate::services::workspace::{Rows, WorkspaceError};

use super::refused;
use super::rows::{Folder, SENDS, change, send};

const SEND: &str = "review_send";

pub(super) struct NewSend<'a> {
    pub(super) folder: &'a Folder,
    pub(super) via: ReviewVia,
    /// The run that is to get it. None for a new one.
    pub(super) run: Option<&'a Id>,
    /// The session that a new one is started from, or whose agents get it.
    pub(super) session: Option<&'a Id>,
    /// The session whose plan it is, and the thread that it came from. Only for a
    /// handoff.
    pub(super) plan: Option<(&'a Id, Option<&'a Id>)>,
    /// The thread that begins with it. None for a coding tool.
    pub(super) thread: Option<&'a Id>,
    /// What the tool gets, to the letter. For agents it is the text of the message
    /// itself and not a copy.
    pub(super) text: ContentId,
    pub(super) source: ReviewSource,
    /// What the user has written. For a note that can wait, so that they have it again
    /// when it does not go. For a plan, as what the run was given of theirs.
    pub(super) note: Option<String>,
    pub(super) comments: &'a [Id],
}

/// Store it as one that waits. Each send does, if only for a moment.
pub(super) fn add(tx: &mut WriteTx<'_>, new: NewSend<'_>) -> Result<Id, WorkspaceError> {
    let id = Id::new();
    let text = &new.text;
    let (target, message) = match new.thread {
        Some(_) => ("chat", Some(text)),
        None => ("coding", None),
    };
    let note = new.note.map(|it| tx.text(ContentKind::BRIEF, it));
    let [one, other] = new.folder.columns();
    let source = match new.source {
        ReviewSource::Comments => "comments",
        ReviewSource::Note => "note",
        ReviewSource::Handoff => "handoff",
    };
    let (plan, thread) = new.plan.unzip();
    let via = match new.via {
        ReviewVia::Argv => "argv",
        ReviewVia::Chat => "chat",
        ReviewVia::Copied => "copied",
    };
    let row = RowChange::insert(
        SEND,
        [("id", (&id).into())],
        [
            one,
            other,
            ("source", source.into()),
            ("target_kind", target.into()),
            ("sent_via", via.into()),
            ("session_id", new.session.into()),
            ("thread_id", new.thread.into()),
            ("run_id", new.run.into()),
            ("state", "queued".into()),
            ("rendered_content_id", text.into()),
            ("message_content_id", message.into()),
            ("brief_content_id", note.as_ref().into()),
            ("plan_session_id", plan.into()),
            ("plan_thread_id", thread.flatten().into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    );
    let event = NewEvent::new(Actor::User, "review_send.queued", SEND, &id)
        .data("workspace_id", &new.folder.id)
        .data("run_id", new.run)
        .row(row);
    let event = new.comments.iter().fold(event, |event, comment| {
        event.row(RowChange::insert(
            "review_send_comment",
            [("send_id", (&id).into()), ("comment_id", comment.into())],
            [],
        ))
    });
    tx.append(event)?;
    turn(tx, Actor::User, new.comments, "queued")?;
    Ok(id)
}

pub(super) fn find(db: &impl Rows, id: &str) -> Result<ReviewSend, WorkspaceError> {
    let found = db.one(&format!("{SENDS} WHERE s.id = ?1"), [id], send)?;
    found.ok_or_else(|| refused("send_not_found", "there is no such send"))
}

pub(super) fn waits(db: &impl Rows, id: &Id) -> Result<bool, StoreError> {
    let state = db.one(
        "SELECT state FROM review_send WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    Ok(state.as_deref() == Some("queued"))
}

/// The run that gets a plan. None for everything else that is sent.
fn run_of_plan(db: &impl Rows, id: &Id) -> Result<Option<Id>, StoreError> {
    let run = db.one(
        "SELECT run_id FROM review_send WHERE id = ?1 AND source = 'handoff'",
        [id.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    run.map(|run| Id::parse(&run)).transpose()
}

/// What the tool gets, as it was stored when the user sent it.
pub(super) fn text(db: &impl Rows, id: &Id) -> Result<Option<String>, StoreError> {
    let text = db.one(
        "SELECT t.body FROM review_send AS s JOIN content AS t ON t.id = s.rendered_content_id
         WHERE s.id = ?1",
        [id.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    Ok(text.flatten())
}

/// The comments in this state that it still decides about: none that was sent once
/// more since then.
fn comments(db: &impl Rows, id: &Id, state: &str) -> Result<Vec<Id>, StoreError> {
    let ids: Vec<String> = db.rows(
        "SELECT c.id FROM review_send_comment AS i JOIN review_comment AS c ON c.id = i.comment_id
         WHERE i.send_id = ?1 AND c.state = ?2
           AND NOT EXISTS (SELECT 1 FROM review_send_comment AS other
             JOIN review_send AS later ON later.id = other.send_id
             WHERE other.comment_id = c.id
               AND later.created_seq > (SELECT created_seq FROM review_send WHERE id = ?1))
         ORDER BY c.created_seq",
        [id.as_str(), state],
        |row| row.get(0),
    )?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// These comments are in this state now.
fn turn(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    comments: &[Id],
    state: &'static str,
) -> Result<(), StoreError> {
    let kind = match state {
        "queued" => "review_comment.queued",
        "sent" => "review_comment.sent",
        "answered" => "review_comment.answered",
        _ => "review_comment.returned",
    };
    for comment in comments {
        change(tx, actor, comment, kind, vec![("state", state.into())])?;
    }
    Ok(())
}

fn update(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &Id,
    kind: &'static str,
    set: Vec<(&'static str, Value)>,
) -> Result<(), WorkspaceError> {
    let now = find(tx, id.as_str())?;
    let set = set.into_iter().chain([("updated_seq", Value::SEQ)]);
    let row = RowChange::update(SEND, [("id", id.into())], set);
    let event = NewEvent::new(actor, kind, SEND, id)
        .data("workspace_id", Value::token(&now.workspace_id)?)
        .row(row);
    tx.append(event)?;
    Ok(())
}

/// That it waits, and that nothing in it was deleted: whoever looks for that among all
/// that wait does so a moment after the deletion.
pub(super) fn check(db: &impl Rows, id: &Id) -> Result<(), WorkspaceError> {
    match waits(db, id)? && !is_deleted(db, id)? {
        true => Ok(()),
        false => Err(over()),
    }
}

/// This run gets it, in the transaction in which the run begins with it. `argument`
/// is what its program is started with. None that has gone, or that was taken back,
/// goes, and none that says something else than what is stored.
///
/// `brief` is where a new run has it.
pub(super) fn sent(
    tx: &mut WriteTx<'_>,
    id: &Id,
    run: &Id,
    argument: &str,
    brief: Option<&ContentId>,
) -> Result<(), WorkspaceError> {
    check(tx, id)?;
    if text(tx, id)?.as_deref() != Some(argument) {
        let differs = "a send has another text than the one that was shown";
        return Err(StoreError::Invalid(differs.to_owned()).into());
    }
    let mut set = vec![
        ("state", "sent".into()),
        ("run_id", run.into()),
        ("reason", Value::NULL),
        ("sent_seq", Value::SEQ),
    ];
    if let Some(brief) = brief {
        set.push(("brief_content_id", brief.into()));
    }
    let gone = comments(tx, id, "queued")?;
    update(tx, Actor::User, id, "review_send.sent", set)?;
    Ok(turn(tx, Actor::User, &gone, "sent")?)
}

/// The program runs with it. Of a plan the tasks are asked for from now on, and what the
/// run has got can be put together again from them. So the copy goes.
pub(super) fn started(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let Some(run) = run_of_plan(tx, id)? else {
        return Ok(());
    };
    Kickoffs::begun(tx, &run, Some(id))?;
    delete_copy(tx, id)
}

pub(super) fn over() -> WorkspaceError {
    refused(
        "send_is_over",
        "this was sent already, or it was taken back",
    )
}

/// It is where it goes to, and no program was started for that: the user takes it to
/// the tool themselves, or agents have it as a message.
pub(super) fn handed_over(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let set = vec![("state", "sent".into()), ("sent_seq", Value::SEQ)];
    let gone = comments(tx, id, "queued")?;
    update(tx, Actor::User, id, "review_send.sent", set)?;
    Ok(turn(tx, Actor::User, &gone, "sent")?)
}

/// Say why it waits longer than until the end of a turn, or that this is all it
/// waits for again.
pub(super) fn set_reason(
    tx: &mut WriteTx<'_>,
    id: &Id,
    reason: Option<ReviewReason>,
) -> Result<(), WorkspaceError> {
    let now = tx.one(
        "SELECT reason FROM review_send WHERE id = ?1 AND state = 'queued'",
        [id.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let reason = reason.map(word);
    if now.is_none_or(|now| now.as_deref() == reason) {
        return Ok(());
    }
    let set = vec![("reason", reason.into())];
    update(tx, Actor::System, id, "review_send.waits", set)
}

/// The run did not get it after all, because its program did not start. It waits
/// again.
pub(super) fn not_sent(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let gone = comments(tx, id, "sent")?;
    let set = vec![
        ("state", "queued".into()),
        ("sent_seq", Value::NULL),
        ("reason", word(ReviewReason::NotTaken).into()),
    ];
    update(tx, Actor::System, id, "review_send.waits", set)?;
    Ok(turn(tx, Actor::System, &gone, "queued")?)
}

/// Keep what a note says for the user, when only its run has it. That run never
/// was, and goes with everything that it has.
pub(super) fn keep_note(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let text = tx.one(
        "SELECT t.body FROM review_send AS s JOIN coding_run AS r ON r.id = s.run_id
           JOIN content AS t ON t.id = s.brief_content_id
         WHERE s.id = ?1 AND s.source = 'note' AND r.brief_content_id = s.brief_content_id",
        [id.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    if let Some(text) = text.flatten() {
        let text = tx.text(ContentKind::BRIEF, text);
        let set = vec![("brief_content_id", (&text).into())];
        update(tx, Actor::System, id, "review_send.kept", set)?;
    }
    Ok(())
}

/// It does not go, and nobody has asked for that. Its comments are drafts again,
/// and what a note says is kept until the user does not want it.
pub(super) fn give_back(
    tx: &mut WriteTx<'_>,
    id: &Id,
    reason: ReviewReason,
) -> Result<(), WorkspaceError> {
    let set = vec![
        ("state", "returned_to_draft".into()),
        ("reason", word(reason).into()),
    ];
    end(tx, Actor::System, id, "review_send.returned", set)?;
    // The app has kept what the user wrote for a plan until it has gone.
    let texts = match run_of_plan(tx, id)? {
        Some(_) => &["rendered_content_id", "brief_content_id"][..],
        None => &["rendered_content_id"],
    };
    purge(tx, Actor::System, id, texts)
}

/// Something in it was deleted for good, so it does not go. Its comments went with the
/// same purge. Of a plan the rest is still there, so the user has to hear of it.
pub(super) fn gone(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    match run_of_plan(tx, id)? {
        Some(_) => give_back(tx, id, ReviewReason::ContentPurged),
        None => cancel(tx, id),
    }
}

/// The user does not want it to go, or it could not. Its comments are drafts again,
/// and nothing else of it stays.
pub(super) fn cancel(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let set = vec![("state", "cancelled".into()), ("reason", Value::NULL)];
    end(tx, Actor::User, id, "review_send.cancelled", set)?;
    let texts = ["rendered_content_id", "brief_content_id"];
    purge(tx, Actor::User, id, &texts)
}

fn end(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &Id,
    kind: &'static str,
    mut set: Vec<(&'static str, Value)>,
) -> Result<(), WorkspaceError> {
    let mut drafts = comments(tx, id, "queued")?;
    drafts.extend(comments(tx, id, "sent")?);
    set.push(("sent_seq", Value::NULL));
    match run_of_plan(tx, id)? {
        // The run was there before, and was given nothing of the plan.
        Some(run) => {
            decisions::not_started(tx, &run, Some(id))?;
            Kickoffs::not_started(tx, &run, Some(id))?;
        }
        // The run can be one that never was.
        None => set.push(("run_id", Value::NULL)),
    }
    update(tx, actor, id, kind, set)?;
    Ok(turn(tx, actor, &drafts, "draft")?)
}

fn purge(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &Id,
    columns: &[&str],
) -> Result<(), WorkspaceError> {
    let mut texts = Vec::new();
    for column in columns {
        let sql = format!("SELECT {column} FROM review_send WHERE id = ?1");
        let text = tx.one(&sql, [id.as_str()], |row| row.get::<_, Option<String>>(0))?;
        if let Some(text) = text.flatten() {
            texts.push(ContentId::parse(&text)?);
        }
    }
    tx.purge(actor, &texts)?;
    Ok(())
}

/// Where a run has what it was started for.
pub(super) fn brief_of(db: &impl Rows, run: &Id) -> Result<Option<ContentId>, StoreError> {
    let brief = db.one(
        "SELECT brief_content_id FROM coding_run WHERE id = ?1",
        [run.as_str()],
        |row| row.get::<_, Option<String>>(0),
    )?;
    let brief = brief.flatten();
    brief.map(|it| ContentId::parse(&it)).transpose()
}

// What follows from what a run does ---------------------------------------------

/// Those that wait.
pub(super) fn waiting(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        "SELECT id FROM review_send WHERE state = 'queued' ORDER BY created_seq",
    )
}

/// Those that the last engine has sent and that nobody has got. The run and what it
/// gets are stored at once, and then the terminal, before a program is started in
/// it. So without a terminal since then there was no program.
pub(super) fn never_got(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        "SELECT s.id FROM review_send AS s JOIN coding_run AS r ON r.id = s.run_id
         WHERE s.state = 'sent' AND s.sent_via = 'argv' AND r.state = 'lost'
           AND NOT EXISTS (SELECT 1 FROM terminal AS t
             WHERE t.coding_run_id = r.id AND t.created_seq > s.sent_seq)
         ORDER BY s.created_seq",
    )
}

/// The plans that the last engine has started a program with, and could not say so any
/// more. What [`started`] deletes is still there then. What was sent of comments is no
/// second copy: it stays until they are deleted.
pub(super) fn copies_left(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        "SELECT s.id FROM review_send AS s JOIN content AS t ON t.id = s.rendered_content_id
         WHERE s.source = 'handoff' AND s.state = 'sent' ORDER BY s.created_seq",
    )
}

/// Delete the copy. That a program has begun with it stays unsaid, because nobody is
/// certain of that.
pub(super) fn delete_copy(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    purge(tx, Actor::System, id, &["rendered_content_id"])
}

/// What has stopped this run after this event, if anything has: its turn was broken
/// off, or its program has ended. The last of it counts. That Goober itself has ended
/// it, to give it the text before this one, does not.
pub(super) fn stopped(
    db: &impl Rows,
    run: &str,
    since: u64,
) -> Result<Option<ReviewReason>, StoreError> {
    let since = i64::try_from(since).unwrap_or(i64::MAX);
    let stopped = db.one(
        &format!(
            "WITH turn AS (
               SELECT e.seq, e.kind, json_extract(e.payload, '$.data.was') AS was
               FROM coding_run AS r JOIN events AS e ON {TURNS} WHERE r.id = ?1)
             SELECT t.kind FROM turn AS t WHERE t.seq > ?2 AND (
               t.kind IN ('coding_run.ended', 'coding_run.lost')
               OR (t.kind = 'coding_run.parked' AND t.seq > coalesce((
                 SELECT max(sent_seq) FROM review_send
                 WHERE run_id = ?1 AND state = 'sent' AND sent_via = 'argv'), 0))
               OR (t.kind = 'coding_run.idle' AND t.was NOT IN ('done', 'starting')
                 AND EXISTS (SELECT 1 FROM turn AS w
                   WHERE w.kind = 'coding_run.working' AND w.seq < t.seq AND w.seq > (
                     SELECT max(b.seq) FROM turn AS b
                     WHERE b.kind = 'coding_run.starting' AND b.seq < t.seq))))
             ORDER BY t.seq DESC LIMIT 1"
        ),
        (run, since),
        |row| row.get::<_, String>(0),
    )?;
    Ok(stopped.map(|kind| match kind.as_str() {
        "coding_run.idle" => ReviewReason::Interrupted,
        _ => ReviewReason::RunEnded,
    }))
}

/// Whether a purge has deleted the text of this one, or something that the text of a plan
/// is a copy of. Then it does not go, whoever asks for that.
pub(super) fn is_deleted(db: &impl Rows, id: &Id) -> Result<bool, WorkspaceError> {
    if text(db, id)?.is_none() {
        return Ok(true);
    }
    Ok(run_of_plan(db, id)?.is_some() && Kickoffs::is_purged(db, id)?)
}

/// Those that wait and whose text a purge has deleted.
pub(super) fn purged(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        "SELECT s.id FROM review_send AS s LEFT JOIN content AS t ON t.id = s.rendered_content_id
         WHERE s.state = 'queued' AND t.body IS NULL ORDER BY s.created_seq",
    )
}

/// Those that a program has got and that ended without ever having said that it had
/// begun. Nobody knows whether it has read them.
fn unheard(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        &format!(
            "SELECT s.id FROM review_send AS s JOIN coding_run AS r ON r.id = s.run_id
             WHERE s.state = 'sent' AND s.sent_via = 'argv' AND s.reason IS NULL
               AND r.state IN ('parked', 'ended', 'lost') AND NOT EXISTS (
                 SELECT 1 FROM events AS e WHERE {TURNS} AND e.kind = 'coding_run.working'
                   AND e.seq > s.sent_seq)
             ORDER BY s.created_seq"
        ),
    )
}

/// Comments that a run has got, and since when it has begun and ended a turn. The
/// turn in which something was only pasted does not count. And those that agents have
/// got, once one of them has said something in their thread to the end.
fn answered(db: &impl Rows) -> Result<Vec<Id>, StoreError> {
    ids(
        db,
        &format!(
            "SELECT c.id FROM review_comment AS c
             WHERE c.state = 'sent' AND (EXISTS (
               SELECT 1 FROM review_send_comment AS i
                 JOIN review_send AS s ON s.id = i.send_id
                 JOIN coding_run AS r ON r.id = s.run_id
                 JOIN events AS e ON {TURNS} AND e.kind = 'coding_run.done'
               WHERE i.comment_id = c.id AND s.state = 'sent' AND e.seq > (
                 SELECT min(e.seq) FROM events AS e
                 WHERE {TURNS} AND e.kind = 'coding_run.working' AND e.seq > s.sent_seq))
             OR EXISTS (
               SELECT 1 FROM review_send_comment AS i
                 JOIN review_send AS s ON s.id = i.send_id AND s.state = 'sent'
                 JOIN message AS m ON m.session_id = s.session_id AND m.thread_id = s.thread_id
               WHERE i.comment_id = c.id AND m.author = 'agent' AND m.state = 'complete'))
             ORDER BY c.created_seq"
        ),
    )
}

/// Whether [`set_news`] has something to write.
pub(super) fn is_news(db: &impl Rows) -> Result<bool, StoreError> {
    Ok(!answered(db)?.is_empty() || !unheard(db)?.is_empty())
}

/// Say of the comments in which there is something to look at, and of the sends
/// that may not have been read, that it is so.
pub(super) fn set_news(tx: &mut WriteTx<'_>) -> Result<(), WorkspaceError> {
    for id in unheard(tx)? {
        let set = vec![("reason", word(ReviewReason::RunEnded).into())];
        update(tx, Actor::System, &id, "review_send.unheard", set)?;
    }
    let answered = answered(tx)?;
    Ok(turn(tx, Actor::System, &answered, "answered")?)
}

fn ids(db: &impl Rows, sql: &str) -> Result<Vec<Id>, StoreError> {
    let ids: Vec<String> = db.rows(sql, [], |row| row.get(0))?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// As it is stored, and as the app gets it.
pub(super) fn word(reason: ReviewReason) -> &'static str {
    match reason {
        ReviewReason::NeedsYou => "needs_you",
        ReviewReason::Interrupted => "interrupted",
        ReviewReason::Errored => "errored",
        ReviewReason::BackgroundWork => "background_work",
        ReviewReason::BackgroundUnknown => "background_unknown",
        ReviewReason::RunEnded => "run_ended",
        ReviewReason::Reopened => "reopened",
        ReviewReason::NotTaken => "not_taken",
        ReviewReason::FolderChanged => "folder_changed",
        ReviewReason::EngineRestarted => "engine_restarted",
        ReviewReason::ConversationChanged => "conversation_changed",
        ReviewReason::ContentPurged => "content_purged",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use goober_secrets::MemoryStore;
    use serde::de::DeserializeOwned;
    use serde_json::json;
    use tempfile::TempDir;

    use crate::database::Database;
    use crate::services::Context;

    use super::super::handing::plans_that_wait;
    use super::super::rows::folder;
    use super::*;

    const SHOWN: &str = "As the user has seen it.";

    fn params<T: DeserializeOwned>(params: serde_json::Value) -> T {
        serde_json::from_value(params).expect("parameters")
    }

    /// A folder with a run, of which only the database knows.
    struct Ground {
        context: Context,
        folder: Folder,
        run: Id,
        _dirs: [TempDir; 2],
    }

    impl Ground {
        async fn new() -> Self {
            let dir = || {
                let mut dir = tempfile::Builder::new();
                dir.prefix("gb-").tempdir_in("/tmp").expect("a directory")
            };
            let dirs = [dir(), dir()];
            let database = Database::open(&dirs[0].path().join("d")).expect("opens");
            let trash = goober_trash::FolderTrash::new(dirs[0].path().join("trash"));
            let secrets = Arc::new(MemoryStore::new());
            let context = Context::new(database, secrets, Arc::new(trash), dirs[0].path());
            let workspace = &context.workspace;
            let channel = params(json!({"name": "Garden", "agents": []}));
            let channel = workspace.create_channel(Actor::User, channel).await;
            let path = dirs[1].path().canonicalize().expect("exists");
            let project = params(json!({
                "channel_id": channel.expect("made").value.id, "name": "Pond",
                "workspace": {"kind": "folder", "path": path},
            }));
            let project = workspace.create_project(None, Actor::User, project).await;
            let project = Id::parse(&project.expect("made").value.id).expect("an id");
            let run = Id::new();
            let new = run.clone();
            let made = context.reviews.write(move |tx| {
                let sql = "SELECT id FROM workspace WHERE project_id = ?1";
                let id = tx.one(sql, [project.as_str()], |row| row.get::<_, String>(0))?;
                let place = tx.text(ContentKind::PATH, "/nowhere");
                let row = RowChange::insert(
                    "coding_run",
                    [("id", (&new).into())],
                    [
                        ("project_id", (&project).into()),
                        ("tool", "claude".into()),
                        ("cwd_content_id", (&place).into()),
                        ("state", "done".into()),
                        ("created_seq", Value::SEQ),
                        ("updated_seq", Value::SEQ),
                    ],
                );
                tx.append(NewEvent::new(Actor::User, "test.run", "coding_run", &new).row(row))?;
                folder(tx, &id.expect("it has one"))
            });
            Self {
                folder: made.await.expect("made").value,
                context,
                run,
                _dirs: dirs,
            }
        }

        async fn write<T: Send + 'static>(
            &self,
            job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, WorkspaceError> + Send + 'static,
        ) -> Result<T, WorkspaceError> {
            Ok(self.context.reviews.write(job).await?.value)
        }

        async fn waiting(&self) -> Id {
            let (folder, run) = (self.folder.clone(), self.run.clone());
            let added = self.write(move |tx| {
                let new = NewSend {
                    folder: &folder,
                    via: ReviewVia::Argv,
                    run: Some(&run),
                    session: None,
                    plan: None,
                    thread: None,
                    text: tx.text(ContentKind::RENDERED_SEND, SHOWN),
                    source: ReviewSource::Comments,
                    note: None,
                    comments: &[],
                };
                add(tx, new)
            });
            added.await.expect("it waits")
        }

        /// A plan for the run, with a background that the user has written.
        async fn plan_waiting(&self) -> Id {
            let run = self.run.clone();
            let of = "SELECT project_id FROM coding_run WHERE id = ?1";
            let project = self
                .write(move |tx| Ok(tx.one(of, [run.as_str()], |row| row.get::<_, String>(0))?));
            let project = project.await.expect("reads").expect("a project");
            let new = params(json!({"project_id": project, "agents": []}));
            let session = self.context.workspace.create_session(Actor::User, new);
            let session = Id::parse(&session.await.expect("made").value.id).expect("an id");
            let (folder, run) = (self.folder.clone(), self.run.clone());
            let added = self.write(move |tx| {
                let new = NewSend {
                    folder: &folder,
                    via: ReviewVia::Argv,
                    run: Some(&run),
                    session: None,
                    plan: Some((&session, None)),
                    thread: None,
                    text: tx.text(ContentKind::RENDERED_SEND, SHOWN),
                    source: ReviewSource::Handoff,
                    note: Some("Do it.".to_owned()),
                    comments: &[],
                };
                let send = add(tx, new)?;
                let row = RowChange::insert(
                    "task_kickoff",
                    [
                        ("coding_run_id", (&run).into()),
                        ("send_id", (&send).into()),
                    ],
                    [
                        ("skipped", true.into()),
                        ("template", 1.into()),
                        ("mentions_written_out", false.into()),
                        ("created_seq", Value::SEQ),
                    ],
                );
                tx.append(NewEvent::new(Actor::User, "test.kickoff", SEND, &send).row(row))?;
                Ok(send)
            });
            added.await.expect("it waits")
        }

        /// The same as when a program is about to be started with this.
        async fn goes(&self, send: &Id, argument: &str) -> Result<(), String> {
            let (send, run, argument) = (send.clone(), self.run.clone(), argument.to_owned());
            let sent = self.write(move |tx| sent(tx, &send, &run, &argument, None));
            sent.await.map_err(|err| err.code().to_owned())
        }
    }

    /// Whoever sends it has made the text again, and can have been wrong.
    #[tokio::test]
    async fn no_other_text_goes_than_the_one_that_was_shown() {
        let ground = Ground::new().await;
        let send = ground.waiting().await;
        for other in [
            "",
            "As the user has seen it",
            "As the user has seen it. And this.",
        ] {
            assert!(ground.goes(&send, other).await.is_err(), "{other}");
            let id = send.clone();
            let waits = ground.write(move |tx| Ok(waits(tx, &id)?)).await;
            assert!(waits.expect("reads"), "it still waits");
        }
        assert_eq!(ground.goes(&send, SHOWN).await, Ok(()));
    }

    #[tokio::test]
    async fn only_what_waits_goes() {
        let ground = Ground::new().await;
        let over = || Err("send_is_over".to_owned());
        let sent = ground.waiting().await;
        assert_eq!(ground.goes(&sent, SHOWN).await, Ok(()));
        assert_eq!(ground.goes(&sent, SHOWN).await, over(), "a second time");

        // With its text still there, so that only its state says so.
        let taken_back = ground.waiting().await;
        let id = taken_back.clone();
        let set = vec![("state", "cancelled".into()), ("reason", Value::NULL)];
        let ended = ground.write(move |tx| end(tx, Actor::User, &id, "review_send.cancelled", set));
        ended.await.expect("ends");
        assert_eq!(ground.goes(&taken_back, SHOWN).await, over());

        let returned = ground.waiting().await;
        let id = returned.clone();
        let back = ground.write(move |tx| give_back(tx, &id, ReviewReason::EngineRestarted));
        back.await.expect("comes back");
        assert_eq!(ground.goes(&returned, SHOWN).await, over());
    }

    /// The deletion is over, and nobody has looked at what waits since. The text of the
    /// send is still there then, and it says what was deleted.
    #[tokio::test]
    async fn no_plan_goes_with_something_that_was_deleted() {
        let ground = Ground::new().await;
        let send = ground.plan_waiting().await;
        assert_eq!(ground.goes(&send, SHOWN).await, Ok(()));

        for text in ["brief_content_id", "rendered_content_id"] {
            let send = ground.plan_waiting().await;
            let id = send.clone();
            let gone = ground.write(move |tx| purge(tx, Actor::User, &id, &[text]));
            gone.await.expect("deletes");
            let over = Err("send_is_over".to_owned());
            assert_eq!(ground.goes(&send, SHOWN).await, over, "{text}");
        }
    }

    /// While its program is being started, the text can still come back.
    #[tokio::test]
    async fn a_plan_is_deleted_until_a_tool_has_it() {
        let ground = Ground::new().await;
        let send = ground.plan_waiting().await;
        let texts = async || {
            let of = [send.to_string()];
            let found = ground.write(move |tx| Ok(plans_that_wait(tx, None, &of)?));
            found.await.expect("reads").len()
        };
        assert_eq!(texts().await, 2, "the whole, and the user's own words");
        assert_eq!(ground.goes(&send, SHOWN).await, Ok(()));
        assert_eq!(texts().await, 2);
        let id = send.clone();
        let begun = ground.write(move |tx| started(tx, &id));
        begun.await.expect("begins");
        assert_eq!(texts().await, 0);
    }

    #[test]
    fn a_reason_is_one_word_everywhere() {
        for reason in [
            ReviewReason::NeedsYou,
            ReviewReason::Interrupted,
            ReviewReason::Errored,
            ReviewReason::BackgroundWork,
            ReviewReason::BackgroundUnknown,
            ReviewReason::RunEnded,
            ReviewReason::Reopened,
            ReviewReason::NotTaken,
            ReviewReason::FolderChanged,
            ReviewReason::EngineRestarted,
            ReviewReason::ConversationChanged,
            ReviewReason::ContentPurged,
        ] {
            assert_eq!(serde_json::json!(reason), word(reason));
        }
    }
}
