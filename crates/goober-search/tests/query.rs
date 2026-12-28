//! What is found, in which order, and what is marked in it.

mod common;

use common::{Desk, Dice, To, group, lines, raw};
use goober_protocol::search::SearchKind;
use goober_protocol::workspace::StoredText;
use goober_search::{Query, Scope, SearchError, search};
use goober_store::{ContentKind, Id, StoreError, Value};

#[test]
fn search_prefix_rank() {
    let desk = Desk::new();
    let channel = desk.channel("Growth", "");
    // The word many times over in a body, in the middle of a title, as the
    // beginning of a title, and as all of one.
    let (project, _) = desk.project(&channel, "shop", "pay pay pay pay pay pay");
    // By the score alone it would come after the other one.
    let (other, _) = desk.project(&channel, "Ways to pay", &"and much more ".repeat(100));
    let session = desk.session(
        &project,
        "Payment step for everybody who wants to pay later",
    );
    let exact = desk.session(&project, "P\u{e0}y");
    let thread = desk.thread(&session, "pay");
    let message = desk.message(&session, "pay");
    desk.message(
        &session,
        "Nobody has to pay for this, whatever else they say about it",
    );

    let found = desk.find("pay");
    let kinds: Vec<_> = found
        .groups
        .iter()
        .map(|group| group.kind.as_str())
        .collect();
    // Two exact titles, as good as each other, and then a title and a body.
    assert_eq!(kinds, ["session", "thread", "project", "message"]);
    let ids = |kind| -> Vec<&str> {
        let hits = group(&found, kind).iter();
        hits.map(|hit| hit.id.as_str()).collect()
    };
    assert_eq!(ids(SearchKind::Session), [exact.as_str(), session.as_str()]);
    assert_eq!(ids(SearchKind::Project), [other.as_str(), project.as_str()]);
    assert_eq!(ids(SearchKind::Thread), [thread.as_str()]);
    assert_eq!(ids(SearchKind::Message)[0], message.as_str());

    // Only the letters that match are marked, in any case and with any accent,
    // and only the last word may go on.
    assert_eq!(
        lines(&found)[..2],
        [
            "session: [P\u{e0}y]",
            "session: [Pay]ment step for everybody who wants to [pay] later",
        ]
    );
    assert_eq!(
        desk.lines("PAYM"),
        ["session: [Paym]ent step for everybody who wants to pay later"]
    );
    assert_eq!(desk.lines("paym step"), [""; 0]);
    assert_eq!(desk.lines("step paym").len(), 1);
    assert_eq!(desk.lines("ste\u{301}p \u{f1}").len(), 0);
    // A purpose is shown only when something in it matches.
    let of_project = group(&found, SearchKind::Project);
    assert_eq!(of_project[0].excerpt, None);
    assert_eq!(
        of_project[1].excerpt.as_ref().expect("a part").marks.len(),
        6
    );

    // All words have to be there, but not in one place.
    assert_eq!(
        desk.lines("shop pay"),
        ["project: [shop] | [pay] [pay] [pay] [pay] [pay] [pay]"]
    );
    // Asked again, it is the same.
    assert_eq!(desk.find("pay"), found);
}

/// Of things that are as good as each other the newest come first, however
/// often the older ones were indexed since.
#[test]
fn the_order_does_not_depend_on_the_index() {
    let desk = Desk::new();
    let project = desk.place();
    let sessions: Vec<Id> = (0..30)
        .map(|_| desk.session(&project, "same name"))
        .collect();
    for session in sessions.iter().step_by(3) {
        let title = To::Text(ContentKind::TITLE, "other");
        desk.change("session", session, vec![("title_content_id", title)]);
        let title = To::Text(ContentKind::TITLE, "same name");
        desk.change("session", session, vec![("title_content_id", title)]);
    }
    let mut newest = sessions;
    newest.sort_by(|a, b| b.cmp(a));
    let found = desk.find("same");
    assert_eq!(found.groups[0].total, 30);
    let hits: Vec<_> = found.groups[0]
        .hits
        .iter()
        .map(|hit| hit.id.as_str())
        .collect();
    let newest: Vec<_> = newest[..20].iter().map(Id::as_str).collect();
    assert_eq!(hits, newest);
}

/// Whoever has no place for a kind asks for the others by name, and gets of them
/// what they would get anyway.
#[test]
fn leaving_a_kind_out_changes_nothing_in_the_others() {
    let desk = Desk::new();
    let channel = desk.channel("Pay", "");
    let (project, _) = desk.project(&channel, "Ways to pay", "");
    for at in 0..30 {
        // The documents are better matches, more of them than fit, and in between.
        desk.plan_document(&project, "Pay", &"pay ".repeat(at + 1));
        let session = desk.session(&project, &format!("Session {at} to pay"));
        desk.message(&session, &"we pay ".repeat(at + 1));
    }
    let rest: Vec<SearchKind> = SearchKind::ALL
        .into_iter()
        .filter(|kind| *kind != SearchKind::PlanDocument)
        .collect();
    for words in ["pay", "we pay", "session pay", "ways"] {
        let all = desk.find(words);
        let some = desk.find_in(words, &rest, Scope::Everything);
        let mut others = all.clone();
        others
            .groups
            .retain(|group| group.kind != SearchKind::PlanDocument);
        assert_eq!(some, others, "{words}");
    }
    let found = desk.find("pay");
    let of = |kind| found.groups.iter().find(|group| group.kind == kind);
    let documents = of(SearchKind::PlanDocument).expect("they are found");
    assert_eq!((documents.total, documents.hits.len()), (30, 20));
    let sessions = of(SearchKind::Session).expect("they are found");
    assert_eq!((sessions.total, sessions.hits.len()), (30, 20));
}

#[test]
fn an_exact_title_is_first_whatever_else_there_is() {
    let desk = Desk::new();
    let channel = desk.channel("Somewhere", "");
    // The score is lower the more text there is.
    let (project, workspace) = desk.project(&channel, "fix", &"and much more ".repeat(100));
    desk.project(&channel, "fix it", "");
    for number in 0..60 {
        desk.session(&project, &format!("Fix {number}"));
    }
    let wanted = desk.session(&project, "FIX!");
    for number in 0..60 {
        desk.session(&project, &format!("{number} fix"));
    }
    let agent = desk.agent("fix-it", "Somebody");
    desk.agent("fix-it-too", "Fix It");
    desk.files(&workspace, &["fix", "fix/one.rs", "src/fix.rs", "fix.rs"]);
    let found = desk.find("fix");
    let first = |kind| &group(&found, kind)[0];
    assert_eq!(first(SearchKind::Session).id, wanted.as_str());
    assert_eq!(first(SearchKind::Project).id, project.as_str());
    assert_eq!(
        first(SearchKind::File).title.as_ref().expect("a name").text,
        "fix"
    );
    assert_eq!(group(&found, SearchKind::Session).len(), 20);
    let sessions = found
        .groups
        .iter()
        .find(|it| it.kind == SearchKind::Session);
    assert_eq!(sessions.expect("some").total, 121);

    // A handle is as good as a name, with and without the sign before it. Of
    // two agents the one that has exactly this handle is first.
    for typed in ["fix-it", "@fix-it", " @FIX-IT "] {
        let found = desk.find(typed);
        let agents = group(&found, SearchKind::Agent);
        assert_eq!(agents.len(), 2, "{typed}");
        assert_eq!(agents[0].id, agent.as_str(), "{typed}");
        assert_eq!(found.groups[0].kind, SearchKind::Agent);
    }
    assert_eq!(desk.lines("@fix-it-t"), ["agent: Fix It | [fix-it-t]oo"]);
}

/// Names that programmers give, and other scripts.
#[test]
fn words_of_every_sort_are_found() {
    let desk = Desk::new();
    let channel = desk.channel("Somewhere", "");
    let (project, workspace) = desk.project(&channel, "Something", "");
    let session = desk.session(&project, "");
    for text in [
        "look at src/checkout/PaymentStep.tsx and use_saved_cards()",
        "\u{1F600}\u{1F600} r\u{e9}sum\u{e9} \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}r\u{e9}sum\u{e9}",
        "请检查付款步骤，然后测试",
        "支払いのステップを確認してください",
        "결제 단계를 확인해 주세요",
        "ตรวจสอบขั้นตอนการชำระเงิน",
        "Проверь шаг оплаты",
        "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940} \u{92e}\u{947}\u{902}",
    ] {
        desk.message(&session, text);
    }
    desk.files(
        &workspace,
        &[
            "src/checkout/PaymentStep.tsx",
            "docs/HTTPServer.md",
            "文档/付款.md",
        ],
    );
    for (typed, found) in [
        // Dots, slashes and underscores separate words, wherever one begins.
        (
            "paymentstep.ts",
            vec![
                "file: [PaymentStep.ts]x | src/checkout/[PaymentStep.ts]x",
                "message: | look at src/checkout/[PaymentStep.ts]x and use_saved_cards()",
            ],
        ),
        (
            "checkout/pay",
            vec![
                "file: [Pay]mentStep.tsx | src/[checkout/Pay]mentStep.tsx",
                "message: | look at src/[checkout/Pay]mentStep.tsx and use_saved_cards()",
            ],
        ),
        (
            "saved_car",
            vec!["message: | look at src/checkout/PaymentStep.tsx and use_[saved_car]ds()"],
        ),
        // A name that is several words in one is taken apart for files only.
        (
            "step",
            vec!["file: Payment[Step].tsx | src/checkout/Payment[Step].tsx"],
        ),
        (
            "server",
            vec!["file: HTTP[Server].md | docs/HTTP[Server].md"],
        ),
        (
            "resume",
            vec![
                "message: | \u{1F600}\u{1F600} [r\u{e9}sum\u{e9}] \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}[r\u{e9}sum\u{e9}]",
            ],
        ),
        ("检查", vec!["message: | 请[检查]付款步骤，然后测试"]),
        (
            "付款",
            vec![
                "file: [付款].md | 文档/[付款].md",
                "message: | 请检查[付款]步骤，然后测试",
            ],
        ),
        ("付 步", vec!["message: | 请检查[付]款[步]骤，然后测试"]),
        (
            "ステップ",
            vec!["message: | 支払いの[ステップ]を確認してください"],
        ),
        ("単", vec![]),
        // Korean words go on after their end, and only the last may do so here.
        ("단계", vec!["message: | 결제 [단계]를 확인해 주세요"]),
        ("결제 단", vec!["message: | [결제] [단]계를 확인해 주세요"]),
        ("การ", vec!["message: | ตรวจสอบขั้นตอน[การ]ชำระเงิน"]),
        ("ОПЛ", vec!["message: | Проверь шаг [опл]аты"]),
        (
            "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}",
            vec!["message: | [\u{939}\u{93f}\u{928}\u{94d}\u{926}]\u{940} \u{92e}\u{947}\u{902}"],
        ),
        // Signs alone are no words.
        ("\u{1F600}", vec![]),
        ("...", vec![]),
        ("", vec![]),
        (" \t\n", vec![]),
    ] {
        assert_eq!(desk.lines(typed), found, "{typed}");
    }
    // One letter finds what begins with it.
    assert_eq!(desk.find("p").groups.len(), 2);
}

#[test]
fn search_query_safe() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    desk.message(&session, "a title: NEAR the \"quotes\" (and more) * OR not");
    desk.session(&project, "title body");
    // What would mean something in a search expression is only words here.
    assert_eq!(
        desk.lines("title:"),
        [
            "session: [title] body",
            "message: | a [title]: NEAR the \"quotes\" (and more) * OR not",
        ]
    );
    assert_eq!(desk.lines("{title body}:title"), [""; 0]);
    assert_eq!(desk.lines("near(the").len(), 1);
    assert_eq!(desk.lines("NOT").len(), 1);
    assert_eq!(desk.lines("title NOT body"), [""; 0]);
    assert_eq!(desk.lines("the OR nothing"), [""; 0]);
    assert_eq!(desk.lines("^title").len(), 2);
    assert_eq!(desk.lines("ti*").len(), 2);

    // Too much is cut off: what is left is looked for.
    let long = format!("title {}", "x".repeat(10_000));
    assert_eq!(desk.lines(&long), [""; 0]);
    assert_eq!(desk.lines(&"title ".repeat(2_000)).len(), 2);
    assert_eq!(
        desk.lines(&format!("{}missing", "title ".repeat(7))).len(),
        0
    );
    assert_eq!(
        desk.lines(&format!("{}missing", "title ".repeat(8))).len(),
        2
    );
    let spaces = format!("{}title", " ".repeat(10_000));
    assert_eq!(desk.lines(&spaces).len(), 2);

    // Pieces of search expressions in any order, and any characters at all.
    const PIECES: [&str; 24] = [
        "\"",
        "\"\"",
        "*",
        "^",
        "NEAR",
        "NEAR(",
        "(",
        ")",
        "title:",
        "{title body} :",
        "- ",
        "+",
        "AND",
        " OR ",
        "NOT ",
        ",",
        "a",
        "quotes",
        " ",
        "\\",
        "'",
        "\0",
        "\u{301}",
        "付",
    ];
    let mut dice = Dice(42);
    for _ in 0..1_500 {
        let mut text: String = (0..dice.below(30)).map(|_| *dice.pick(&PIECES)).collect();
        for _ in 0..dice.below(4) {
            let any = char::from_u32(dice.below(0x11_0000) as u32).unwrap_or('"');
            let mut places = text.char_indices().map(|(at, _)| at);
            let at = places.nth(dice.below(8)).unwrap_or(text.len());
            text.insert(at, any);
        }
        // Panics on an error.
        lines(&desk.find(&text));
    }
    for byte in 0..=255u8 {
        desk.find(&char::from(byte).to_string().repeat(2));
    }
}

#[test]
fn search_scope_filters() {
    let desk = Desk::new();
    let mut all = Vec::new();
    let mut scopes = Vec::new();
    for name in ["one", "two"] {
        let channel = desk.channel(&format!("quokka channel {name}"), "");
        let (project, workspace) = desk.project(&channel, &format!("quokka project {name}"), "");
        let session = desk.session(&project, &format!("quokka session {name}"));
        desk.thread(&session, &format!("quokka thread {name}"));
        desk.message(&session, &format!("quokka message {name}"));
        desk.files(&workspace, &[&format!("quokka-{name}.rs")]);
        desk.plan_document(&project, &format!("quokka document {name}"), "");
        scopes.push((channel, project, name));
    }
    // A second project in the first channel.
    let (second, _) = desk.project(&scopes[0].0, "quokka project more", "");
    desk.agent("quokka", "Agent");
    let found = |kinds: &[SearchKind], scope: Scope| {
        let mut found = lines(&desk.find_in("quokka", kinds, scope));
        for line in &mut found {
            *line = line.replace(['[', ']'], "");
        }
        found.sort();
        found
    };
    all.extend(found(&SearchKind::ALL, Scope::Everything));
    assert_eq!(all.len(), 16);

    for (channel, project, name) in &scopes {
        let of_project: Vec<_> = all
            .iter()
            .filter(|line| line.contains(name) && !line.starts_with("channel"))
            .cloned()
            .collect();
        assert_eq!(of_project.len(), 6);
        let scope = Scope::Projects(vec![project.clone()]);
        assert_eq!(found(&SearchKind::ALL, scope), of_project);
        let more = |line: &&String| line.contains(name) || *name == "one" && line.contains("more");
        let of_channel: Vec<_> = all.iter().filter(more).cloned().collect();
        let scope = Scope::Channel(channel.clone());
        assert_eq!(found(&SearchKind::ALL, scope), of_channel);
    }
    let both = scopes
        .iter()
        .map(|(_, project, _)| project.clone())
        .collect();
    assert_eq!(found(&SearchKind::ALL, Scope::Projects(both)).len(), 12);
    assert_eq!(found(&SearchKind::ALL, Scope::Projects(vec![])), [""; 0]);

    for kind in SearchKind::ALL {
        let of_kind: Vec<_> = all
            .iter()
            .filter(|line| line.starts_with(kind.as_str()))
            .cloned()
            .collect();
        assert_eq!(found(&[kind], Scope::Everything), of_kind);
        assert!(!of_kind.is_empty());
    }
    assert_eq!(found(&[], Scope::Everything), [""; 0]);
    let few = [SearchKind::Message, SearchKind::Project];
    let scope = Scope::Projects(vec![second]);
    assert_eq!(found(&few, scope), ["project: quokka project more"]);

    // An id that nothing has is a mistake, and not an empty place.
    let ask = |scope| {
        let query = Query {
            text: "quokka".to_owned(),
            kinds: SearchKind::ALL.to_vec(),
            scope,
            limit: 5,
            near: None,
        };
        search(&desk.store, &query)
    };
    let missing = ask(Scope::Channel(Id::new()));
    assert!(matches!(missing, Err(SearchError::NoSuchChannel)));
    let missing = ask(Scope::Projects(vec![scopes[0].1.clone(), Id::new()]));
    assert!(matches!(missing, Err(SearchError::NoSuchProject)));
}

/// A result says where it is and what became of it.
#[test]
fn results_say_where_they_are() {
    let desk = Desk::new();
    let channel = desk.channel("quokka", "");
    let (project, workspace) = desk.project(&channel, "quokka", "");
    let session = desk.session(&project, "quokka");
    let thread = desk.thread(&session, "quokka");
    let agent = desk.agent("quokka", "quokka");
    let message = desk.add(
        "message",
        vec![
            ("session_id", To::Value((&session).into())),
            ("thread_id", To::Value((&thread).into())),
            ("kind", To::Value("recap".into())),
            ("author", To::Value("agent".into())),
            ("agent_id", To::Value((&agent).into())),
            ("body_content_id", To::Text(ContentKind::RECAP, "quokka")),
            ("state", To::Value("interrupted".into())),
            ("placed_seq", To::Value(Value::SEQ)),
        ],
    );
    desk.files(&workspace, &["quokka"]);
    let document = desk.plan_document(&project, "quokka", "");
    desk.change(
        "plan_document",
        &document,
        vec![
            ("state", To::Value("archived".into())),
            ("plan_session_id", To::Value((&session).into())),
        ],
    );
    desk.change(
        "session",
        &session,
        vec![("state", To::Value("archived".into()))],
    );
    desk.change(
        "project",
        &project,
        vec![("state", To::Value("closed".into()))],
    );
    desk.change(
        "channel",
        &channel,
        vec![("archived", To::Value(true.into()))],
    );
    desk.change("agent", &agent, vec![("archived", To::Value(true.into()))]);
    desk.change(
        "thread",
        &thread,
        vec![("status", To::Value("parked".into()))],
    );
    desk.change(
        "workspace",
        &workspace,
        vec![("state", To::Value("missing".into()))],
    );

    let found = desk.find("quokka");
    assert_eq!(found.groups.len(), 8);
    let hit = |kind| group(&found, kind)[0].clone();
    for (kind, id, state) in [
        (SearchKind::Session, session.to_string(), "archived"),
        (SearchKind::Project, project.to_string(), "closed"),
        (SearchKind::Channel, channel.to_string(), "archived"),
        (SearchKind::Agent, agent.to_string(), "archived"),
        (SearchKind::Thread, thread.to_string(), "parked"),
        (SearchKind::Message, message.to_string(), "interrupted"),
        (SearchKind::File, format!("{workspace}/quokka"), "missing"),
        (SearchKind::PlanDocument, document.to_string(), "archived"),
    ] {
        let hit = hit(kind);
        assert_eq!((hit.id, hit.state.as_str()), (id, state));
        assert_eq!(hit.created_at.is_some(), kind != SearchKind::File);
        let owned = ![SearchKind::Channel, SearchKind::Agent].contains(&kind);
        assert_eq!(hit.channel_id.is_some(), owned);
    }
    let message = hit(SearchKind::Message);
    assert_eq!(message.title, None);
    assert_eq!(message.thread_id.as_deref(), Some(thread.as_str()));
    assert_eq!(message.author.as_deref(), Some("agent"));
    assert_eq!(message.agent_id.as_deref(), Some(agent.as_str()));
    let title = |hit: &goober_protocol::search::SearchHit| hit.session_title.clone();
    let text = StoredText::Text("quokka".to_owned());
    assert_eq!(title(&message), Some(text.clone()));
    assert_eq!(title(&hit(SearchKind::Thread)), Some(text.clone()));
    let document = hit(SearchKind::PlanDocument);
    assert_eq!(title(&document), Some(text));
    assert_eq!(document.session_id.as_deref(), Some(session.as_str()));
    let wrote = (document.author.as_deref(), document.agent_id);
    assert_eq!(wrote, (Some("user"), None));
    let seq: i64 = raw(desk.path())
        .query_row("SELECT max(seq) FROM events", [], |row| row.get(0))
        .expect("reads");
    assert_eq!(found.seq, seq as u64);

    // The title is purged: the session is not found by it, and its messages
    // say so.
    desk.purge("session", "title_content_id", &session);
    let found = desk.find("quokka");
    assert_eq!(group(&found, SearchKind::Session), []);
    let message = &group(&found, SearchKind::Message)[0];
    assert_eq!(title(message), Some(StoredText::Purged));
}

/// Even if the index were wrong, a result has no text that the store has not.
#[test]
fn an_index_that_is_wrong_shows_nothing_that_is_gone() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    let channel = desk.channel("quokka", "quokka");
    let gone = [
        ("agent", desk.agent("quokka", "quokka")),
        ("session", desk.session(&project, "quokka")),
        ("thread", desk.thread(&session, "quokka")),
        ("message", desk.message(&session, "quokka")),
        ("project", desk.project(&channel, "quokka", "quokka").0),
        ("channel", channel),
    ];
    assert_eq!(desk.find("quokka").groups.len(), gone.len());
    for (number, (kind, id)) in gone.iter().enumerate() {
        let columns: &[&str] = match *kind {
            "agent" => &["name_content_id", "handle_content_id"],
            "session" | "thread" => &["title_content_id"],
            "message" => &["body_content_id"],
            _ => &["name_content_id", "purpose_content_id"],
        };
        for column in columns {
            desk.purge(kind, column, id);
        }
        let db = raw(desk.path());
        let number = 1_000 + number as i64;
        db.execute(
            "INSERT INTO search_doc (id, kind, ref_id, title_content_id, updated_seq)
             VALUES (?1, ?2, ?3, 'x', 1)",
            (number, kind, id.as_str()),
        )
        .expect("inserts");
        db.execute(
            "INSERT INTO search_fts (rowid, title, body) VALUES (?1, 'quokka', 'quokka')",
            [number],
        )
        .expect("inserts");
    }
    assert_eq!(desk.find("quokka").groups, []);
}

/// The tokenizer of the index and the one that finds the marks are the same,
/// and the number of words in a title is where it is looked for.
#[test]
fn the_index_is_made_as_this_crate_believes() {
    let desk = Desk::new();
    let db = raw(desk.path());
    let sql: String = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'search_fts'",
            [],
            |row| row.get(0),
        )
        .expect("reads");
    assert!(
        sql.contains("tokenize = 'unicode61 remove_diacritics 2'"),
        "{sql}"
    );
    assert!(sql.contains("title, body,"), "{sql}");
    let project = desk.place();
    for words in [1, 2, 31, 100] {
        let title = vec!["quokka"; words].join(" ");
        let session = desk.session(&project, &title);
        let size: Vec<u8> = db
            .query_row(
                "SELECT sz FROM search_fts_docsize WHERE id =
                   (SELECT id FROM search_doc WHERE ref_id = ?1)",
                [session.as_str()],
                |row| row.get(0),
            )
            .expect("reads");
        assert_eq!(size, [words as u8, 0]);
    }
}

/// A search holds its read for as long as it looks, and not while it marks.
#[test]
fn a_purge_goes_on_beside_searches() {
    let desk = Desk::new();
    let project = desk.place();
    let session = desk.session(&project, "");
    let messages: Vec<Id> = (0..60)
        .map(|number| desk.message(&session, &format!("quokka {number}")))
        .collect();
    std::thread::scope(|scope| {
        let searching = scope.spawn(|| {
            let mut last = u64::MAX;
            loop {
                let query = Query {
                    text: "quokka".to_owned(),
                    kinds: vec![SearchKind::Message],
                    scope: Scope::Everything,
                    limit: 50,
                    near: None,
                };
                let found = match search(&desk.store, &query) {
                    Ok(found) => found,
                    // A purge may end a read. Then the client asks again.
                    Err(SearchError::Store(StoreError::ReadExpired | StoreError::ReadersBusy)) => {
                        continue;
                    }
                    Err(err) => panic!("{err:?}"),
                };
                let Some(group) = found.groups.first() else {
                    break;
                };
                assert!(group.total <= last, "nothing comes back");
                last = group.total;
                for line in lines(&found) {
                    assert!(line.contains("[quokka]"), "{line}");
                }
            }
        });
        for message in &messages {
            desk.purge("message", "body_content_id", message);
        }
        searching.join().expect("finds nothing in the end");
    });
}
