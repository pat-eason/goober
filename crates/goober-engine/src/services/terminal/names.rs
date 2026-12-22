//! What the user calls a terminal.
//!
//! Only the user names one, with `terminal.rename`. A program can ask for a
//! title as often as it likes: nothing here reads what a terminal shows, and no
//! other code writes the column.

use std::borrow::Cow;

use goober_protocol::terminal::{RenameTerminal, Terminal};
use goober_protocol::workspace::{Limits, Versioned};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, Store, StoreError, WriteTx,
};

use super::{Terminals, rows};
use crate::connection::AppOrigin;
use crate::services::workspace::{Rows, WorkspaceError, rows::content_id, same};

const NAME: &str = "SELECT name_content_id FROM terminal WHERE id = ?1";

impl Terminals {
    /// Whether its program runs makes no difference.
    pub(super) async fn rename(
        &self,
        _: &AppOrigin,
        params: RenameTerminal,
    ) -> Result<Versioned<Terminal>, WorkspaceError> {
        let this = self.clone();
        let job = move |store: &Store| {
            let mut found = store.write(move |tx| rename(tx, &params))?.value;
            this.add_screen(&mut found.value);
            Ok(found)
        };
        self.inner.database.run(job).await
    }
}

fn rename(
    tx: &mut WriteTx<'_>,
    params: &RenameTerminal,
) -> Result<Versioned<Terminal>, WorkspaceError> {
    let now = rows::find(tx, &params.id)?.value;
    let name = name(&params.name)?;
    if same(now.name.as_ref(), name.as_deref()) {
        return rows::find(tx, &params.id);
    }
    let id = Id::parse(&now.id)?;
    // The name before this one stays, so that the user can go back to it. The
    // event is what a purge finds it by.
    let previous = content_id(tx, NAME, [id.as_str()])?;
    let name = name.map(|name| tx.text(ContentKind::NAME, name));
    tx.append(
        NewEvent::new(Actor::User, "terminal.renamed", "terminal", &id)
            .data("previous_name_content_id", previous.as_ref())
            .row(RowChange::update(
                "terminal",
                [("id", (&id).into())],
                [("name_content_id", name.as_ref().into())],
            )),
    )?;
    rows::find(tx, id.as_str())
}

/// One line that shows all there is in it. None when nothing is left of it.
///
/// What is stored can be sent back as it is, which is how a name is brought
/// back: written out twice is the same as once.
fn name(text: &str) -> Result<Option<Cow<'_, str>>, WorkspaceError> {
    let name = goober_text::visible(text.trim(), "");
    if name.chars().nth(Limits::NAME).is_some() {
        return Err(WorkspaceError::refused(
            "text_too_long",
            format!(
                "this name is too long; choose one of at most {} characters",
                Limits::NAME
            ),
        ));
    }
    Ok((!name.is_empty()).then_some(name))
}

/// The name of the terminal that a coding run had last. The next one gets it,
/// because for the user they are the same thing.
pub(super) fn of_run(db: &impl Rows, run: &Id) -> Result<Option<ContentId>, StoreError> {
    content_id(
        db,
        "SELECT t.name_content_id FROM terminal AS t
           JOIN content AS c ON c.id = t.name_content_id
         WHERE t.coding_run_id = ?1
           AND t.created_seq = (SELECT max(created_seq) FROM terminal WHERE coding_run_id = ?1)",
        [run.as_str()],
    )
}

#[cfg(test)]
mod tests {
    use goober_protocol::workspace::StoredText;

    use super::*;

    #[test]
    fn a_name_shows_all_that_is_in_it() {
        let written = |text| name(text).expect("fits").map(Cow::into_owned);
        for (text, shown) in [
            ("  dev server ", Some("dev server")),
            ("", None),
            (" \t\n", None),
            ("log\u{202E}txt.exe", Some("log<U+202E>txt.exe")),
            ("a\nb", Some("a<U+000A>b")),
            ("\u{1b}]0;claude\u{7}", Some("<U+001B>]0;claude<U+0007>")),
            ("\u{200B}", Some("<U+200B>")),
            ("Büro 🧪", Some("Büro 🧪")),
        ] {
            assert_eq!(written(text).as_deref(), shown, "{text:?}");
            // So it can come back.
            assert_eq!(written(shown.unwrap_or("")).as_deref(), shown, "{text:?}");
        }
    }

    #[test]
    fn a_name_that_fits_can_always_come_back() {
        let most = "é".repeat(Limits::NAME);
        assert_eq!(name(&most).expect("fits").as_deref(), Some(&*most));
        name(&format!("{most}é")).expect_err("too long");
        // Twelve of them are 96 characters.
        let hidden = "\u{202E}".repeat(12);
        let stored = name(&hidden).expect("fits").expect("a name");
        assert_eq!(name(&stored).expect("fits").as_deref(), Some(&*stored));
        name(&"\u{202E}".repeat(13)).expect_err("too long when it is written out");
    }

    #[test]
    fn a_purged_name_is_not_the_name_there_is_none() {
        assert!(!same(Some(&StoredText::Purged), None));
    }
}
