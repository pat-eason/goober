//! What somebody else than the app finds of a document: that it is there and
//! what it is called, and never a key that the user typed. What the app gets is
//! in `tests/plan_documents_search.rs`.

use goober_protocol::plan_documents::{ListPlanDocuments, PlanDocumentState};
use goober_protocol::search::{PreviewOf, SearchHit, SearchKind, SearchPreview};
use goober_protocol::tasks::PlanScope;
use goober_search::{Query, Scope};

use super::change::Change;
use super::testing::Desk;

/// With the shape of a key, and none.
const KEY: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
const MASK: &str = "<left out: looks like a key>";

async fn found(desk: &Desk, text: &str) -> Vec<SearchHit> {
    let query = Query {
        text: text.to_owned(),
        kinds: SearchKind::ALL.to_vec(),
        scope: Scope::Everything,
        limit: 20,
        near: None,
    };
    let found = desk.search.find(query).await.expect("searches");
    let documents = found.groups.into_iter();
    let mut documents = documents.filter(|group| group.kind == SearchKind::PlanDocument);
    documents.next().map_or(Vec::new(), |group| group.hits)
}

#[tokio::test(flavor = "multi_thread")]
async fn others_find_a_document_without_its_keys() {
    let desk = Desk::new().await;
    let id = desk.begin("Water the garden.\n").await;
    // The agent wrote it, and it says nothing secret. A part of it stays out all
    // the same: nobody can tell from a part whether it is one of a key.
    let hits = found(&desk, "garden").await;
    assert_eq!(hits.len(), 1);
    assert_eq!((&hits[0].id, &hits[0].excerpt), (&id.to_string(), &None));

    // Now the user types a key, with something to find on both sides of it.
    let text = format!("Water the garden.\nroses {KEY} tulips\n\u{202e}weeds\n");
    let save = Change::Text { base: 1, text };
    desk.as_user(&id, save).await.expect("saves");
    let name = Change::Title(format!("Beds {KEY}"));
    desk.as_user(&id, name).await.expect("renames");
    for words in ["roses", "tulips", "roses tulips", "beds", KEY] {
        let hits = found(&desk, words).await;
        assert_eq!(hits.len(), 1, "{words}");
        let title = hits[0].title.as_ref().expect("a title");
        assert_eq!(title.text, format!("Beds {MASK}"), "{words}");
        assert_eq!((title.marks.len(), &hits[0].excerpt), (0, &None), "{words}");
    }

    let of = PreviewOf {
        kind: SearchKind::PlanDocument,
        id: id.to_string(),
    };
    let shown = desk.search.preview(of).await.expect("shows it").value;
    let told = serde_json::to_string(&shown).expect("json");
    assert!(!told.contains(KEY), "{told}");
    let SearchPreview::PlanDocument { text, more, .. } = shown else {
        panic!("it is a document");
    };
    let expected = format!("Water the garden.\nroses {MASK} tulips\n<U+202E>weeds\n");
    assert_eq!((text, more), (expected, false));
}

/// The list of the documents says it to everybody who may read it, so a result
/// does as well.
#[tokio::test(flavor = "multi_thread")]
async fn others_are_told_who_wrote_it() {
    let desk = Desk::new().await;
    let id = desk.begin("Water the garden.\n").await;
    let agent = desk.agent.to_string();
    let writer = |hit: &SearchHit| (hit.author.clone(), hit.agent_id.clone());
    let hits = found(&desk, "garden").await;
    assert_eq!(writer(&hits[0]), (Some("agent".into()), Some(agent)));
    assert_eq!(writer(&hits[0]), listed(&desk).await);

    let text = "Water the garden.\nEvery evening.\n".to_owned();
    let save = Change::Text { base: 1, text };
    desk.as_user(&id, save).await.expect("saves");
    let hits = found(&desk, "garden").await;
    assert_eq!(writer(&hits[0]), (Some("user".into()), None));
    assert_eq!(writer(&hits[0]), listed(&desk).await);
}

/// Who wrote the only document, as the list says it to a connected tool.
async fn listed(desk: &Desk) -> (Option<String>, Option<String>) {
    let all = ListPlanDocuments {
        project_id: desk.project.to_string(),
        scope: PlanScope::All,
        state: PlanDocumentState::Active,
        after: None,
        limit: None,
    };
    let page = desk.documents.list_for(desk.outside(), all).await;
    let by = &page.expect("lists").items[0].written_by;
    (Some(by.kind.as_str().to_owned()), by.agent_id.clone())
}

/// A text ends somewhere in the preview, and that can be in the middle of a key.
#[tokio::test(flavor = "multi_thread")]
async fn no_half_of_a_key_is_shown() {
    let desk = Desk::new().await;
    let id = desk.begin("x\n").await;
    for before in [3_950, 3_970, 3_990, 3_999, 4_000] {
        let text = format!("{} {KEY}\n", "x".repeat(before));
        let base = desk.version(&id).await;
        let save = Change::Text { base, text };
        desk.as_user(&id, save).await.expect("saves");
        let of = PreviewOf {
            kind: SearchKind::PlanDocument,
            id: id.to_string(),
        };
        let shown = desk.search.preview(of).await.expect("shows it").value;
        let SearchPreview::PlanDocument { text, more, .. } = shown else {
            panic!("it is a document");
        };
        assert!(!text.contains("ghp_"), "{before}");
        assert!(text.chars().count() <= 4_000, "{before}");
        assert_eq!(more, before + 2 + MASK.len() > 4_000, "{before}");
    }
}
