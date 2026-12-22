//! Who wrote which line, against a model that is too simple to be wrong.
//!
//! The model has a document as a list of lines, each with the version that it was
//! written in, and it does every change in the slowest way there is. After each
//! change the runs in the database have to say the same.

use goober_protocol::plan_documents::GetPlanDocument;
use goober_store::Id;

use super::change::Change;
use super::rows::stored;
use super::testing::{Chance, Desk, seed, slow_save};

/// What a document should be.
struct Model {
    id: Id,
    version: u32,
    text: String,
    /// For each line, the version that it was written in.
    written: Vec<u32>,
}

impl Model {
    fn new(id: Id, text: &str) -> Self {
        Self {
            id,
            version: 1,
            text: text.to_owned(),
            written: vec![1; text.split_inclusive('\n').count()],
        }
    }

    fn save(&mut self, text: &str) {
        if self.text != text {
            self.version += 1;
            self.written = slow_save(&self.text, &self.written, text, self.version);
            self.text = text.to_owned();
        }
    }

    /// That the database has exactly this.
    async fn check(&self, desk: &Desk, why: &str) {
        let (id, version) = (self.id.clone(), self.version);
        let read = desk.documents.read(move |r| stored(r, &id, version));
        let is = read.await.expect("reads").expect("the version is there");
        assert_eq!(is.text, self.text, "{why}");
        assert_eq!(is.lines.0, self.written, "{why}");
        let of = GetPlanDocument {
            id: self.id.to_string(),
            version: None,
        };
        let whole = desk.documents.get(of).await.expect("reads").value;
        assert_eq!(whole.document.version, self.version, "{why}");
    }
}

/// A line that is often there already.
fn some_line(chance: &mut Chance) -> String {
    const WORDS: [&str; 10] = [
        "",
        "",
        "",
        "```",
        "- [ ] x",
        "a",
        "b",
        "Never push.",
        "e\u{301}",
        "\tx",
    ];
    match chance.one_in(2) {
        true => (*chance.of(&WORDS)).to_owned(),
        false => format!("line {}", chance.below(60)),
    }
}

fn some_text(chance: &mut Chance, most: usize) -> String {
    let lines = (0..chance.below(most + 1)).map(|_| some_line(chance) + "\n");
    let mut text: String = lines.collect();
    if chance.one_in(4) {
        text.pop();
    }
    text
}

/// What the user makes out of a text: a few lines more, less, elsewhere or with
/// another word in them.
fn typed_over(chance: &mut Chance, text: &str) -> String {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
    for _ in 0..=chance.below(3) {
        let at = chance.below(lines.len() + 1);
        match chance.below(5) {
            0 | 1 => lines.insert(at, some_line(chance) + "\n"),
            2 if at < lines.len() => drop(lines.remove(at)),
            3 if at < lines.len() => {
                let line = lines.remove(at);
                lines.insert(chance.below(lines.len() + 1), line);
            }
            _ if at < lines.len() => lines[at].insert(0, 'x'),
            _ => {}
        }
    }
    let mut text = lines.concat();
    match chance.below(12) {
        0 => drop(text.pop()),
        1 => text.push('\n'),
        _ => {}
    }
    text
}

#[tokio::test(flavor = "multi_thread")]
async fn runs_are_what_the_model_says() {
    let seed = seed("runs_are_what_the_model_says");
    let mut chance = Chance(seed);
    let desk = Desk::new().await;
    for document in 0..8 {
        let text = some_text(&mut chance, 12);
        let mut model = Model::new(desk.begin(&text).await, &text);
        for turn in 0..150 {
            let why = format!("GOOBER_TEST_SEED={seed}, document {document}, turn {turn}");
            let text = typed_over(&mut chance, &model.text);
            let base = model.version;
            let save = Change::Text {
                base,
                text: text.clone(),
            };
            desk.as_user(&model.id, save).await.expect(&why);
            model.save(&text);
            model.check(&desk, &why).await;
        }
    }
}
