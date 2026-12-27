//! Who wrote which line, against a model that is too simple to be wrong.
//!
//! The model does every change in the slowest way there is. It has the text of a
//! document as single characters, and each knows the line that it came from. So a
//! line of the text before stays with whoever wrote it when it is still a line of
//! its own afterwards, with exactly its characters, and no passage of an edit was
//! in it. After each change the runs in the database have to say the same.

use std::collections::BTreeMap;

use goober_protocol::plan_documents::{
    AppendToPlanDocument, EditPlanDocument, GetPlanDocument, PlanDocumentEdit,
    ReplaceInPlanDocument,
};
use goober_protocol::workspace::StoredText;
use goober_store::Id;

use super::change::{Change, Done};
use super::edits::Edits;
use super::testing::{Chance, Desk, seed, slow_save};
use super::{Caller, Outcome};

/// Who changes something. The user is the first.
const WRITERS: [&str; 4] = ["user", "agent", "assistant", "outside"];
const USER: usize = 0;
const AGENT: usize = 1;
const ASSISTANT: usize = 2;
const OUTSIDE: usize = 3;

/// What a document should be.
struct Model {
    id: Id,
    text: String,
    /// For each line, the version that it was written in.
    written: Vec<u32>,
    /// For each version, who wrote it, and whether the user took it.
    versions: Vec<(usize, bool)>,
    /// For each version, its text and who wrote its lines, to go back to.
    were: Vec<(String, Vec<u32>)>,
    /// What waits, by who wants it.
    waiting: BTreeMap<usize, (String, Vec<PlanDocumentEdit>)>,
}

/// What becomes of a text with some edits.
struct Edited {
    text: String,
    written: Vec<u32>,
    /// It touches something of the user's.
    is_the_users: bool,
}

/// A character of a text that is being changed, with the line it was in.
type Letter = (char, Option<usize>);

/// As others than the user see it. These tests hide nothing else.
fn seen(text: &str) -> String {
    text.replace('\u{200b}', "<U+200B>")
}

fn split(text: &str) -> Vec<String> {
    text.split_inclusive('\n').map(str::to_owned).collect()
}

fn says(line: &str) -> &str {
    line.trim_end_matches('\n')
}

impl Model {
    fn new(id: Id, text: &str) -> Self {
        let written = vec![1; split(text).len()];
        Self {
            id,
            text: text.to_owned(),
            versions: vec![(AGENT, false)],
            were: vec![(text.to_owned(), written.clone())],
            written,
            waiting: BTreeMap::new(),
        }
    }

    fn version(&self) -> u32 {
        u32::try_from(self.versions.len()).expect("fits")
    }

    fn save(&mut self, text: &str) {
        if self.text != text {
            let next = self.version() + 1;
            let written = slow_save(&self.text, &self.written, text, next);
            self.now_is(USER, false, text.to_owned(), written);
        }
    }

    /// The user goes back to a version. Whoever wrote a line there wrote it.
    fn restore(&mut self, version: u32) {
        let (text, written) = self.were[version as usize - 1].clone();
        if text != self.text {
            self.now_is(USER, false, text, written);
        }
    }

    fn now_is(&mut self, by: usize, taken: bool, text: String, written: Vec<u32>) {
        self.versions.push((by, taken));
        self.were.push((text.clone(), written.clone()));
        (self.text, self.written) = (text, written);
    }

    /// The text with these edits, written in the version after this one, or why
    /// that can't be.
    fn edited(&self, by: usize, edits: &[PlanDocumentEdit]) -> Result<Edited, &'static str> {
        let is = split(&self.text);
        let shown: Vec<String> = match by {
            USER => is.clone(),
            _ => is.iter().map(|line| seen(line)).collect(),
        };
        let mut letters: Vec<Letter> = Vec::new();
        for (at, line) in shown.iter().enumerate() {
            letters.extend(line.chars().map(|it| (it, Some(at))));
        }
        let mut passages: Vec<(usize, usize, Vec<char>)> = Vec::new();
        for edit in edits {
            let PlanDocumentEdit::Replace(edit) = edit else {
                continue;
            };
            let old: Vec<char> = edit.old.chars().collect();
            let is_at = |at: &usize| {
                let there = letters[*at..].iter().map(|it| it.0);
                there.take(old.len()).eq(old.iter().copied())
            };
            let places: Vec<usize> = (0..letters.len()).filter(is_at).collect();
            match places[..] {
                [] => return Err("no_match"),
                [at] => passages.push((at, at + old.len(), edit.new.chars().collect())),
                _ => return Err("several_matches"),
            }
        }
        for (one, a) in passages.iter().enumerate() {
            for b in &passages[one + 1..] {
                if a.0 < b.1 && b.0 < a.1 {
                    return Err("overlapping_edits");
                }
            }
        }
        // Everything in a passage goes, and what is written instead has no line.
        let in_passage = |at: usize| passages.iter().find(|it| (it.0..it.1).contains(&at));
        let touched: Vec<usize> = (0..letters.len())
            .filter(|at| in_passage(*at).is_some())
            .filter_map(|at| letters[at].1)
            .collect();
        let mut new: Vec<Letter> = Vec::new();
        for (at, letter) in letters.iter().enumerate() {
            match in_passage(at) {
                Some(passage) if passage.0 == at => {
                    new.extend(passage.2.iter().map(|it| (*it, None)));
                }
                Some(_) => {}
                None => new.push(*letter),
            }
        }
        for edit in edits {
            if let PlanDocumentEdit::Append(edit) = edit {
                // This ends the last line, which stays what it is.
                if let Some((_, line)) = new.last().copied().filter(|it| it.0 != '\n') {
                    new.push(('\n', line));
                }
                new.extend(edit.append.chars().map(|it| (it, None)));
            }
        }
        self.lines_of(&new, &is, &shown, &touched)
    }

    /// Which lines of the text before are still there in `new`.
    fn lines_of(
        &self,
        new: &[Letter],
        is: &[String],
        shown: &[String],
        touched: &[usize],
    ) -> Result<Edited, &'static str> {
        let mut edited = Edited {
            text: String::new(),
            written: Vec::new(),
            is_the_users: false,
        };
        let mut stayed = Vec::new();
        for line in new.split_inclusive(|it| it.0 == '\n') {
            let text: String = line.iter().map(|it| it.0).collect();
            // The line that it is, when all of it comes from there.
            let from = line[0].1.filter(|from| {
                line.iter().all(|it| it.1 == Some(*from))
                    && !touched.contains(from)
                    && says(&text) == says(&shown[*from])
            });
            match from {
                Some(from) => {
                    stayed.push(from);
                    edited.text += says(&is[from]);
                    edited.text += if text.ends_with('\n') { "\n" } else { "" };
                    edited.written.push(self.written[from]);
                }
                None => {
                    edited.text += &text;
                    edited.written.push(self.version() + 1);
                }
            }
        }
        for at in (0..is.len()).filter(|at| !stayed.contains(at)) {
            if is[at] != shown[at] {
                return Err("passage_fixed");
            }
            let (writer, taken) = self.versions[self.written[at] as usize - 1];
            edited.is_the_users |= writer == USER || taken;
        }
        Ok(edited)
    }

    fn becomes(&mut self, by: usize, taken: bool, edited: Edited) {
        self.now_is(by, taken, edited.text, edited.written);
    }

    /// That the database has exactly this.
    async fn check(&self, desk: &Desk, why: &str) {
        let of = GetPlanDocument {
            id: self.id.to_string(),
            version: None,
        };
        let is = desk.documents.get(of).await.expect("reads").value;
        assert_eq!(is.document.version, self.version(), "{why}");
        let text = match (is.typed, is.text) {
            (Some(text), _) | (None, StoredText::Text(text)) => text,
            (None, StoredText::Purged) => panic!("it has a text: {why}"),
        };
        assert_eq!(text, self.text, "{why}");
        let mut written = Vec::new();
        for it in is.passages {
            let (writer, taken) = self.versions[it.written_in as usize - 1];
            assert_eq!(it.written_by.kind.as_str(), WRITERS[writer], "{why}");
            assert_eq!(it.taken, taken, "{why}");
            written.extend((0..it.lines).map(|_| it.written_in));
        }
        assert_eq!(written, self.written, "{why}");
        assert_eq!(is.proposals.len(), self.waiting.len(), "{why}");
        assert_eq!(is.document.waiting as usize, self.waiting.len(), "{why}");
        for (by, (id, edits)) in &self.waiting {
            let it = is.proposals.iter().find(|it| it.id == *id);
            let fits = self.edited(*by, edits);
            let fits = fits.is_ok_and(|to| to.text != self.text);
            assert_eq!(it.expect("waits").fits, fits, "{why}");
        }
    }
}

/// A line that is often there already.
fn some_line(chance: &mut Chance) -> String {
    const WORDS: [&str; 11] = [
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
        "\u{1f600}",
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
    let mut lines = split(text);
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
    // Something that nobody else can see, and not too often.
    if chance.one_in(12) {
        let at = chance.below(lines.len() + 1);
        lines.insert(at, "hides\u{200b}\n".to_owned());
    }
    let mut text = lines.concat();
    match chance.below(12) {
        0 => drop(text.pop()),
        1 => text.push('\n'),
        _ => {}
    }
    text
}

fn adding(append: String) -> PlanDocumentEdit {
    PlanDocumentEdit::Append(AppendToPlanDocument { append })
}

fn replacing(old: String, new: String) -> PlanDocumentEdit {
    PlanDocumentEdit::Replace(ReplaceInPlanDocument { old, new })
}

/// The same without its last character, unless there is no other.
fn without_end(mut old: String) -> String {
    if old.chars().nth(1).is_some() {
        old.pop();
    }
    old
}

/// A few edits of a text. Most of them can be done.
fn some_edits(chance: &mut Chance, text: &str) -> Vec<PlanDocumentEdit> {
    let letters: Vec<char> = text.chars().collect();
    let lines = split(text);
    let mut edits = Vec::new();
    for _ in 0..=chance.below(3) {
        if letters.is_empty() || chance.one_in(5) {
            let more = some_text(chance, 3);
            edits.push(adding(match more.is_empty() {
                true => some_line(chance) + "\n",
                false => more,
            }));
            continue;
        }
        let old: String = match chance.below(3) {
            // From anywhere to anywhere.
            0 => {
                let from = chance.below(letters.len());
                let many = 1 + chance.below(24);
                letters.iter().skip(from).take(many).collect()
            }
            // Some whole lines, with the last line break or without it.
            _ => {
                let from = chance.below(lines.len());
                let many = 1 + chance.below(3);
                let old: String = lines.iter().skip(from).take(many).cloned().collect();
                match chance.one_in(3) {
                    true => without_end(old),
                    false => old,
                }
            }
        };
        let new = match chance.below(6) {
            0 => String::new(),
            1 => some_line(chance),
            // The same again, and a copy of it.
            2 => old.clone(),
            3 => old.repeat(2),
            4 => format!("{old}x"),
            _ => some_text(chance, 3),
        };
        edits.push(replacing(old, new));
    }
    edits
}

/// One change by somebody, in both.
async fn edit(desk: &Desk, model: &mut Model, by: usize, edits: Vec<PlanDocumentEdit>, why: &str) {
    let expected = model.edited(by, &edits);
    let base = model.version();
    if by == USER {
        let its = Edits::by_the_user(edits).expect(why);
        let edit = Change::Edits { base, edits: its };
        match (desk.as_user(&model.id, edit).await, expected) {
            (Ok(Done::Changed), Ok(to)) => model.becomes(USER, false, to),
            (Ok(Done::Same), Ok(to)) => assert_eq!(to.text, model.text, "{why}"),
            (Err(err), Err(code)) => assert_eq!(err.code(), code, "{why}"),
            (done, expected) => panic!("{done:?}, not {:?}: {why}", expected.map(|it| it.text)),
        }
        return;
    }
    let who: Caller = match by {
        AGENT => desk.agent(),
        ASSISTANT => Desk::assistant(),
        _ => desk.outside(),
    };
    let params = EditPlanDocument {
        id: model.id.to_string(),
        base_version: base,
        edits: edits.clone(),
    };
    let done = desk.documents.edit_for(who, params).await;
    match (done.map(|it| it.outcome), expected) {
        (Ok(Outcome::Applied), Ok(to)) => {
            assert!(!to.is_the_users && by != OUTSIDE, "it has to wait: {why}");
            model.becomes(by, false, to);
        }
        (Ok(Outcome::Unchanged), Ok(to)) => assert_eq!(to.text, model.text, "{why}"),
        (
            Ok(Outcome::Waits {
                proposal_id,
                instead_of_another,
            }),
            Ok(to),
        ) => {
            assert!(to.is_the_users || by == OUTSIDE, "it need not wait: {why}");
            let before = model.waiting.insert(by, (proposal_id, edits));
            assert_eq!(before.is_some(), instead_of_another, "{why}");
        }
        (Err(err), Err(code)) => assert_eq!(err.code(), code, "{why}"),
        (done, expected) => panic!("{done:?}, not {:?}: {why}", expected.map(|it| it.text)),
    }
}

/// The user decides on one of those that wait.
async fn decide(desk: &Desk, model: &mut Model, chance: &mut Chance, why: &str) {
    let by = AGENT + chance.below(3);
    let Some((id, edits)) = model.waiting.remove(&by) else {
        return;
    };
    if chance.one_in(4) {
        desk.leave(&id).await.expect(why);
        return;
    }
    let done = desk.take(&id).await.expect(why);
    match model.edited(by, &edits) {
        Ok(to) if to.text != model.text => {
            assert_eq!(done, Done::Changed, "{why}");
            model.becomes(by, true, to);
        }
        Ok(_) | Err(_) => assert_eq!(done, Done::Stale, "{why}"),
    }
}

/// The user takes everything out and the agent begins again. A text that only
/// grows makes the model slow, and one that is all the user's tests little.
async fn begin_again(desk: &Desk, model: &mut Model, chance: &mut Chance, why: &str) {
    if !model.text.is_empty() {
        let all = replacing(model.text.clone(), String::new());
        edit(desk, model, USER, vec![all], why).await;
    }
    let more = adding(some_text(chance, 12) + "a\nb");
    edit(desk, model, AGENT, vec![more], why).await;
    model.check(desk, why).await;
}

/// A last line of a single character that is more than one byte, with no line
/// break after it. The random edits once took its end off, and what was left to
/// look for was empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_last_line_of_one_character() {
    let why = "a last line of one character";
    let smile = || "\u{1f600}".to_owned();
    assert_eq!(without_end(smile()), smile());
    assert_eq!(without_end(smile() + "\n"), smile());

    let desk = Desk::new().await;
    let text = "a\n".to_owned() + &smile();
    let mut model = Model::new(desk.begin(&text).await, &text);
    // Nothing is not a passage, and not one that is there more than once either.
    let nothing = EditPlanDocument {
        id: model.id.to_string(),
        base_version: 1,
        edits: vec![replacing(String::new(), "x".to_owned())],
    };
    let refused = desk.documents.edit_for(desk.agent(), nothing).await;
    let refused = refused.expect_err("it says nothing");
    assert_eq!(refused.code(), "edit_empty");
    model.check(&desk, why).await;
    // All of the line is found.
    let all = vec![replacing(smile(), "b".to_owned())];
    edit(&desk, &mut model, AGENT, all, why).await;
    model.check(&desk, why).await;
    assert_eq!(
        (model.text.as_str(), &model.written[..]),
        ("a\nb", &[1, 2][..])
    );
}

/// Thousands of changes by four kinds of writers.
#[tokio::test(flavor = "multi_thread")]
async fn runs_are_what_the_model_says() {
    let seed = seed("runs_are_what_the_model_says");
    let mut chance = Chance(seed);
    let desk = Desk::new().await;
    let (mut taken, mut restored) = (0, 0);
    let mut by_writer = [0; 4];
    for document in 0..8 {
        let text = some_text(&mut chance, 12);
        let mut model = Model::new(desk.begin(&text).await, &text);
        for turn in 0..400 {
            let why = format!("GOOBER_TEST_SEED={seed}, document {document}, turn {turn}");
            match chance.below(10) {
                0 if chance.one_in(4) => {
                    let version = chance.below(model.versions.len()) + 1;
                    let version = u32::try_from(version).expect("fits");
                    let back = Change::Restore {
                        base: model.version(),
                        version,
                    };
                    let same = model.were[version as usize - 1].0 == model.text;
                    let done = desk.as_user(&model.id, back).await.expect(&why);
                    assert_eq!(done == Done::Same, same, "{why}");
                    model.restore(version);
                    restored += usize::from(!same);
                }
                0 => {
                    let text = typed_over(&mut chance, &model.text);
                    let save = Change::Text {
                        base: model.version(),
                        text: text.clone(),
                    };
                    desk.as_user(&model.id, save).await.expect(&why);
                    model.save(&text);
                }
                1 | 2 => decide(&desk, &mut model, &mut chance, &why).await,
                by => {
                    // The agent the most, so that not everything is the user's.
                    let by = [USER, AGENT, AGENT, AGENT, ASSISTANT, ASSISTANT, OUTSIDE][by - 3];
                    let edits = match by {
                        USER => some_edits(&mut chance, &model.text),
                        _ => some_edits(&mut chance, &seen(&model.text)),
                    };
                    edit(&desk, &mut model, by, edits, &why).await;
                }
            }
            model.check(&desk, &why).await;
            if split(&model.text).len() > 40 || turn % 40 == 39 {
                begin_again(&desk, &mut model, &mut chance, &why).await;
            }
        }
        for (by, is_taken) in &model.versions {
            by_writer[*by] += 1;
            taken += usize::from(*is_taken);
        }
    }
    // Otherwise this has shown less than it says.
    println!("versions by {WRITERS:?}: {by_writer:?}, {taken} taken, {restored} restored");
    assert!(taken > 20 && restored > 10 && by_writer.iter().all(|it| *it > 5));
}
