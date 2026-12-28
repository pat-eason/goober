//! What the user is still writing and has given to nobody yet.
//!
//! The page of the app keeps nothing on the drive, on purpose: a browser's storage is
//! out of reach of a purge. So it gives a copy of each such text to the engine, which
//! gives all of them back when the app starts. The engine doesn't look into them. It
//! makes sure of three things: that only the app gets them, that they go when what
//! they are about is deleted for good (the schema does that), and that they always go
//! into one answer.
//!
//! It is what the user has *not* said. So nothing of it is an event, in the search, in
//! what an agent is given, or in a log.

use goober_protocol::message::{Empty, ErrorBody};
use goober_protocol::unsent::{KeepUnsent, UnsentKept, UnsentLimits, UnsentText, UnsentTexts};
use goober_store::{StoreError, Unsent};

use super::workspace::WorkspaceError;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

#[derive(Clone)]
struct UnsentStore(Database);

impl UnsentStore {
    async fn list(&self) -> Result<UnsentTexts, WorkspaceError> {
        let all = self.0.run(|store| store.read(|r| r.unsent()));
        let all: Vec<Unsent> = all.await.map_err(WorkspaceError::from)?;
        let items = all.into_iter().map(|it| UnsentText {
            name: it.name,
            text: it.text,
        });
        Ok(UnsentTexts {
            items: items.collect(),
        })
    }

    async fn keep(&self, params: KeepUnsent) -> Result<UnsentKept, WorkspaceError> {
        let KeepUnsent { name, text } = params;
        if !is_name(&name) {
            return Err(WorkspaceError::refused(
                "bad_params",
                "the name of an unsent text has only letters, digits, dashes, dots and slashes",
            ));
        }
        let kept = self.0.run(move |store| {
            store.write(move |tx| {
                let Some(text) = text else {
                    tx.forget_unsent(&name)?;
                    return Ok::<_, StoreError>(true);
                };
                let size = size_of(&name, &text);
                let it = Unsent { name, text };
                let fits = size <= UnsentLimits::TEXT;
                let kept = fits && tx.keep_unsent(&it, size, UnsentLimits::ALL)?;
                if !kept {
                    // What was there is older than what the user has on the screen. They
                    // would take it for all that they wrote.
                    tx.forget_unsent(&it.name)?;
                }
                Ok(kept)
            })
        });
        let kept = kept.await.map_err(WorkspaceError::from)?.value;
        Ok(UnsentKept { kept })
    }
}

fn is_name(name: &str) -> bool {
    let is_part = |it: u8| it.is_ascii_alphanumeric() || matches!(it, b'-' | b'.' | b'/');
    (1..=UnsentLimits::NAME).contains(&name.len()) && name.bytes().all(is_part)
}

/// How many bytes it has in an answer, with its name and a comma. A line break has two
/// there, and some characters have six.
fn size_of(name: &str, text: &str) -> usize {
    let (name, text) = (name.to_owned(), text.to_owned());
    let it = serde_json::to_string(&UnsentText { name, text });
    it.map_or(usize::MAX, |it| it.len() + 1)
}

pub(super) fn register(registry: &mut Registry, database: &Database) {
    let it = UnsentStore(database.clone());
    let list = it.clone();
    registry.method("unsent.list", move |_: AppOrigin, _: Empty| {
        let it = list.clone();
        async move { it.list().await.map_err(ErrorBody::from) }
    });
    registry.method("unsent.keep", move |_: AppOrigin, params: KeepUnsent| {
        let it = it.clone();
        async move { it.keep(params).await.map_err(ErrorBody::from) }
    });
}
