//! The one function that changes a document, asked by those who have no other way
//! to ask it for this.

use goober_protocol::plan_documents::{EditPlanDocument, PlanDocumentEdit, ReplaceInPlanDocument};

use super::*;
use crate::services::plan_documents::Outcome;
use crate::services::plan_documents::proposals::{find_waiting, leave, take};
use crate::services::plan_documents::purge::purge;
use crate::services::plan_documents::testing::Desk;

fn code<T>(done: Result<T, DocumentError>) -> String {
    let refused = done.err().map(|err| err.code().to_owned());
    refused.unwrap_or_else(|| "nothing was refused".to_owned())
}

/// Whoever is not the user is refused by what writes, whatever a later part
/// of the engine lets them ask.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_user_writes_a_whole_text() {
    let desk = Desk::new().await;
    let id = desk.begin("One\n").await;
    let typed = Change::Text {
        base: 1,
        text: "Mine\n".to_owned(),
    };
    desk.as_user(&id, typed).await.expect("saves");
    let edit = EditPlanDocument {
        id: id.to_string(),
        base_version: 2,
        edits: vec![PlanDocumentEdit::Replace(ReplaceInPlanDocument {
            old: "Mine".to_owned(),
            new: "Yours".to_owned(),
        })],
    };
    let told = desk.documents.edit_for(desk.agent(), edit).await;
    let Outcome::Waits { proposal_id, .. } = told.expect("fine").outcome else {
        panic!("it has to wait");
    };
    for caller in [desk.agent(), Desk::assistant(), desk.outside()] {
        let (id, proposal) = (id.clone(), proposal_id.clone());
        let refused = desk.write(move |tx| {
            let who = Who::from(caller);
            let text = |text: &str| Change::Text {
                base: 2,
                text: text.to_owned(),
            };
            let back = Change::Restore {
                base: 2,
                version: 1,
            };
            let waiting = find_waiting(tx, &proposal)?;
            let refused = [
                code(change(tx, &who, &id, back)),
                code(change(tx, &who, &id, text("Theirs\n"))),
                // Also when nothing would be different.
                code(change(tx, &who, &id, text("Mine\n"))),
                code(change(tx, &who, &id, Change::Title("Theirs".to_owned()))),
                code(change(tx, &who, &id, Change::Take(waiting))),
                code(take(tx, &who, &proposal)),
                code(leave(tx, &who, &proposal)),
                code(purge(tx, &who, &id)),
            ];
            Ok((refused, find(tx, &id)?.version))
        });
        let (refused, version) = refused.await.expect("asks");
        assert_eq!(refused, ["only_the_user"; 8]);
        assert_eq!(version, 2);
    }
    assert_eq!(desk.take(&proposal_id).await.expect("takes"), Done::Changed);
}

/// What the user wrote is compared once more before anything is written. Nothing
/// that works gets here with something else.
#[tokio::test(flavor = "multi_thread")]
async fn what_would_be_lost_is_noticed() {
    let desk = Desk::new().await;
    let id = desk.begin("One\n").await;
    let typed = Change::Text {
        base: 1,
        text: "One\nMine\nTwo\n".to_owned(),
    };
    desk.as_user(&id, typed).await.expect("saves");
    let read = desk.documents.read(move |r| stored(r, &id, 2)).await;
    let is = read.expect("reads").expect("is there");
    let applied = |text: &str, lines: &[u32]| Applied {
        text: text.to_owned(),
        lines: Lines(lines.to_vec()),
        touched: Vec::new(),
        places: Vec::new(),
    };
    for (text, lines) in [
        ("One\nMine\nTwo\n", &[1, 2, 2][..]),
        ("x\nMine\ny\nTwo", &[3, 2, 3, 2]),
        ("Mine\nTwo\nx", &[2, 2, 3]),
    ] {
        assert!(check_nothing_lost(&is, &applied(text, lines)).is_ok());
    }
    for (text, lines) in [
        // Gone, in another order, with other words, and with another name.
        ("One\nMine\n", &[1, 2][..]),
        ("One\nTwo\nMine\n", &[1, 2, 2]),
        ("One\nMine!\nTwo\n", &[1, 2, 2]),
        ("One\nMine\nTwo\n", &[1, 2, 3]),
        ("Mine\nMine\nTwo\n", &[2, 2, 2]),
    ] {
        assert!(check_nothing_lost(&is, &applied(text, lines)).is_err());
    }
}
