//! Sending to agents: a new thread in a session, which begins with the text.
//!
//! The thread, its first message and that the comments were sent are one
//! transaction. From then on it is a conversation like any other, with the limits
//! that the user has chosen and with what each agent may do there anyway. The text
//! asks nobody: who answers is who the user has chosen, whoever is named in it.

use std::collections::BTreeSet;
use std::sync::Arc;

use goober_protocol::review::{ReviewAgent, ReviewAgents, ReviewInThread, ReviewThread, ReviewVia};
use goober_protocol::workspace::{Limits, SessionState};
use goober_store::{Actor, ContentId, Id, StoreError};
use goober_text::visible;

use crate::bound::Shown;
use crate::connection::AppOrigin;
use crate::services::chat::{NewMessage, Place, can_reply, store_message};
use crate::services::threads::{BranchPoint, NewThread, fork_thread};
use crate::services::workspace::{Rows, WorkspaceError, participants};

use super::rows::{Folder, SENDS, send};
use super::sends::{self, NewSend};
use super::shown::{Held, changed};
use super::{Reviews, refused};

/// The kind of the message, and who has opened its thread.
const REVIEW: &str = "review";

/// The thread that would begin, with everybody who gets what is said in it. It is
/// what the user agrees to, so it is looked up again when something is sent.
pub(super) fn thread(
    db: &impl Rows,
    folder: &Folder,
    to: &ReviewAgents,
) -> Result<ReviewThread, WorkspaceError> {
    let no_session = || refused("session_not_found", "to: there is no such session");
    let session = Id::parse(&to.session_id).map_err(|_| no_session())?;
    let all = participants(db, &session)?.ok_or_else(no_session)?;
    if all.project != folder.project {
        return Err(refused(
            "session_not_in_project",
            "to: this session is about another project than the comments",
        ));
    }
    if all.state != SessionState::Open {
        return Err(refused("session_closed", "to: this session is closed"));
    }
    let nobody = || refused("nobody_to_answer", "to: one of these agents cannot answer");
    let mut seen = BTreeSet::new();
    let mut agents = Vec::new();
    for id in to.agent_ids.iter().filter(|id| seen.insert(*id)) {
        let agent = all.agents.iter().find(|it| it.id.as_str() == id.as_str());
        let agent = agent.filter(|it| can_reply(it)).ok_or_else(nobody)?;
        agents.push(ReviewAgent {
            id: id.clone(),
            provider: agent.provider.clone(),
            model: agent.model.clone(),
        });
    }
    if agents.is_empty() {
        return Err(nobody());
    }
    Ok(ReviewThread {
        session_id: to.session_id.clone(),
        title: title(folder.branch.as_deref()),
        agents,
    })
}

/// After the branch, which says it to whoever has several.
fn title(branch: Option<&str>) -> String {
    let title = match branch {
        Some(branch) => format!("Review of {}", visible(branch, "")),
        None => "Review of the changes".to_owned(),
    };
    title.chars().take(Limits::TITLE).collect()
}

impl Reviews {
    /// Begin the thread with exactly what was shown, or store nothing at all.
    pub(super) async fn ask(
        &self,
        _origin: AppOrigin,
        shown: Arc<Shown<Held>>,
    ) -> Result<Id, WorkspaceError> {
        let done = self.write(move |tx| {
            let now = shown.from.now(tx)?;
            now.check(&shown)?;
            let new = now.thread.as_ref().ok_or_else(changed)?;
            let session = Id::parse(&new.session_id)?;
            let to = new.agents.iter().map(|it| Id::parse(&it.id));
            let to = to.collect::<Result<Vec<_>, _>>()?;
            let thread = NewThread {
                from: Place::main(session.clone()),
                at: BranchPoint::End,
                title: Some(new.title.clone()),
                origin: Some(REVIEW),
            };
            let thread = fork_thread(tx, Actor::User, thread)?;
            let place = Place {
                session,
                thread: Some(thread),
            };
            let message = NewMessage {
                place: place.clone(),
                kind: REVIEW,
                text: now.text.clone(),
                to: Some(to),
            };
            let message = store_message(tx, Actor::User, message)?.value;
            let new = NewSend {
                folder: &now.folder,
                via: ReviewVia::Chat,
                run: None,
                session: Some(&place.session),
                plan: None,
                thread: place.thread.as_ref(),
                comments: &now.comment_ids(),
                source: shown.from.what.source(),
                note: None,
                text: text_of(tx, &message.id)?,
            };
            let send = sends::add(tx, new)?;
            sends::handed_over(tx, &send)?;
            Ok::<_, WorkspaceError>((send, place))
        });
        let (send, place) = done.await?.value;
        self.inner.chat.start(place);
        Ok(send)
    }
}

/// The text of a message. A send has no copy of it, so whoever deletes the message
/// for good deletes it here too.
fn text_of(db: &impl Rows, message: &str) -> Result<ContentId, WorkspaceError> {
    let text = db.one(
        "SELECT body_content_id FROM message WHERE id = ?1",
        [message],
        |row| row.get::<_, String>(0),
    )?;
    let text = text.ok_or_else(|| refused("message_not_found", "there is no such message"))?;
    Ok(ContentId::parse(&text)?)
}

/// The threads that still have this comment, in the message that they began with.
pub(super) fn threads_with(
    db: &impl Rows,
    comment: &Id,
) -> Result<Vec<ReviewInThread>, StoreError> {
    let sql = format!(
        "{SENDS} JOIN review_send_comment AS i ON i.send_id = s.id
           JOIN content AS said ON said.id = s.message_content_id
         WHERE i.comment_id = ?1 ORDER BY s.created_seq"
    );
    let sends = db.rows(&sql, [comment.as_str()], send)?;
    Ok(sends.into_iter().filter_map(|it| it.thread).collect())
}

/// The messages with what was sent of this project. With its comments they go too.
pub(in crate::services) fn messages_of(
    db: &impl Rows,
    project: &Id,
) -> Result<Vec<Id>, StoreError> {
    let ids = db.rows(
        "SELECT m.id FROM review_send AS s
           JOIN message AS m ON m.session_id = s.session_id AND m.thread_id = s.thread_id
             AND m.body_content_id = s.message_content_id
         WHERE s.workspace_id IN (SELECT id FROM workspace WHERE project_id = ?1)
           OR s.build_worktree_id IN (SELECT id FROM build_worktree WHERE project_id = ?1)
         ORDER BY m.created_seq",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_fits_and_hides_nothing() {
        assert_eq!(title(Some("goober/cart")), "Review of goober/cart");
        assert_eq!(title(None), "Review of the changes");
        assert_eq!(title(Some("a\u{202e}b")), "Review of a<U+202E>b");
        assert_eq!(title(Some(&"x".repeat(900))).chars().count(), Limits::TITLE);
    }
}
