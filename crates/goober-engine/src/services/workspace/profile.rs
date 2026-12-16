//! What the user says about themselves.

use goober_protocol::workspace::{Limits, Profile, TextPurge, UpdateProfile, Versioned};
use goober_store::{
    Actor, ContentId, ContentKind, NewEvent, RowChange, StoreError, Value, WriteTx,
};

use super::rows::{content_id, same, text, versioned};
use super::{Rows, Workspace, WorkspaceError, purge, words};

/// There is one user, so this names a row rather than a person.
pub(super) const THE_USER: &str = "user";

impl Workspace {
    pub async fn profile(&self) -> Result<Versioned<Profile>, WorkspaceError> {
        self.read(|r| versioned(r, profile(r)?)).await
    }

    pub async fn update_profile(
        &self,
        actor: Actor,
        params: UpdateProfile,
    ) -> Result<Versioned<Profile>, WorkspaceError> {
        let done = self.write(move |tx| update(tx, actor, params)).await?;
        Ok(done.value)
    }

    /// Delete the text about the user for good, with every earlier one. A
    /// session that started with one of them loses it as well.
    pub async fn purge_about(&self, actor: Actor) -> Result<Versioned<TextPurge>, WorkspaceError> {
        self.purge_texts(move |tx| {
            let texts = purge::every_text(tx, "profile", THE_USER, "about_content_id")?;
            if !texts.is_empty() {
                let row = RowChange::update(
                    "profile",
                    [("id", THE_USER.into())],
                    [("updated_seq", Value::SEQ)],
                );
                let event = NewEvent::new(actor, "profile.about_purged", "profile", THE_USER);
                tx.append(event.row(row))?;
            }
            tx.purge(actor, &texts)?;
            Ok(())
        })
        .await
    }
}

fn profile(db: &impl Rows) -> Result<Profile, StoreError> {
    let found = db.one(
        "SELECT p.name_content_id, n.body, p.call_me_content_id, c.body, p.about_content_id, a.body
         FROM profile AS p
           LEFT JOIN content AS n ON n.id = p.name_content_id
           LEFT JOIN content AS c ON c.id = p.call_me_content_id
           LEFT JOIN content AS a ON a.id = p.about_content_id
         WHERE p.id = ?1",
        [THE_USER],
        |row| {
            Ok(Profile {
                name: text(row, 0, 1)?,
                call_me: text(row, 2, 3)?,
                about: text(row, 4, 5)?,
            })
        },
    )?;
    Ok(found.unwrap_or_default())
}

/// The text that a session which starts now is about. None when there is none,
/// or when it was purged: a session cannot start with text that is gone.
pub(super) fn about(db: &impl Rows) -> Result<Option<ContentId>, StoreError> {
    content_id(
        db,
        "SELECT c.id FROM profile AS p JOIN content AS c ON c.id = p.about_content_id
         WHERE p.id = ?1",
        [THE_USER],
    )
}

fn update(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: UpdateProfile,
) -> Result<Versioned<Profile>, WorkspaceError> {
    let now = profile(tx)?;
    let name = params
        .name
        .map(|it| words::short("name", &it, Limits::NAME));
    let call_me = params
        .call_me
        .map(|it| words::short("call_me", &it, Limits::NAME));
    let about = params
        .about
        .map(|it| words::long("about", it, Limits::ABOUT));
    let mut event = NewEvent::new(actor, "profile.updated", "profile", THE_USER);
    let mut set = Vec::new();
    for (column, kind, new, now) in [
        ("name_content_id", ContentKind::NAME, name, &now.name),
        (
            "call_me_content_id",
            ContentKind::NAME,
            call_me,
            &now.call_me,
        ),
        ("about_content_id", ContentKind::PROFILE, about, &now.about),
    ] {
        let Some(new) = new.transpose()? else {
            continue;
        };
        if same(now.as_ref(), new.as_deref()) {
            continue;
        }
        let id = new.map(|new| tx.text(kind, new));
        event = event.data(column, id.as_ref());
        set.push((column, Value::from(id.as_ref())));
    }
    if !set.is_empty() {
        set.push(("updated_seq", Value::SEQ));
        tx.append(event.row(RowChange::upsert("profile", [("id", THE_USER.into())], set)))?;
    }
    let profile = profile(tx)?;
    versioned(tx, profile)
}
