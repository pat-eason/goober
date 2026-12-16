//! The paths of files: which are kept, and that they go with their workspace.

mod common;

use std::collections::BTreeSet;

use common::{Canary, Desk, To, raw, replace_files};
use goober_protocol::search::SearchKind;
use goober_search::{FilePlan, FileStep, MAX_FILES, Scope};
use goober_store::{Actor, Id, NewEvent, PurgeOutcome, RowChange, StoreError};

/// The `ref_id` of every file in the index.
fn refs(desk: &Desk) -> BTreeSet<String> {
    let db = raw(desk.path());
    let mut refs = db
        .prepare("SELECT ref_id FROM search_doc WHERE kind = 'file'")
        .expect("prepares");
    let refs = refs.query_map([], |row| row.get(0)).expect("runs");
    refs.collect::<Result<_, _>>().expect("reads")
}

#[test]
fn search_files_paths() {
    let desk = Desk::new();
    let channel = desk.channel("Somewhere", "");
    let (_, one) = desk.project(&channel, "one", "");
    let (_, two) = desk.project(&channel, "two", "");
    let of = |workspace: &Id, path: &str| format!("{workspace}/{path}");

    // Two workspaces of one repository have the same files.
    for workspace in [&one, &two] {
        assert_eq!(desk.files(workspace, &["src/main.rs", "README.md"]), (2, 0));
    }
    let both = [&one, &two].map(|it| [of(it, "src/main.rs"), of(it, "README.md")]);
    assert_eq!(refs(&desk), both.concat().into_iter().collect());
    assert_eq!(desk.find("main").groups[0].total, 2);

    // Other files: only what is different is written.
    let numbers = || -> Vec<i64> {
        let sql = "SELECT id FROM search_doc WHERE ref_id LIKE '%README.md' ORDER BY id";
        let db = raw(desk.path());
        let mut numbers = db.prepare(sql).expect("prepares");
        let numbers = numbers.query_map([], |row| row.get(0)).expect("runs");
        numbers.collect::<Result<_, _>>().expect("reads")
    };
    let before = numbers();
    assert_eq!(
        desk.files(&one, &["README.md", "src/lib.rs", "README.md"]),
        (2, 0)
    );
    assert_eq!(numbers(), before);
    assert_eq!(desk.find("main").groups[0].total, 1);
    assert_eq!(desk.lines("lib"), ["file: [lib].rs | src/[lib].rs"]);

    // Anything else than the path of a file in there is left out.
    let odd = [
        "/etc/hosts",
        "../secret",
        "a/../../b",
        ".git/config",
        "",
        "x/",
        "good/file",
    ];
    assert_eq!(desk.files(&one, &odd), (1, 6));
    let mut kept = vec![of(&one, "good/file")];
    kept.extend(both[1].clone());
    assert_eq!(refs(&desk), kept.into_iter().collect());

    // A workspace that does not exist has no files.
    let (step, ..) = replace_files(&desk.store, &Id::new(), vec!["a".to_owned()]);
    assert_eq!(step, FileStep::Gone);
}

#[test]
fn no_more_files_than_the_most() {
    let desk = Desk::new();
    let channel = desk.channel("Somewhere", "");
    let (_, workspace) = desk.project(&channel, "one", "");
    let paths = |from: usize| -> Vec<String> {
        let paths = from..from + MAX_FILES + 5;
        paths.map(|number| format!("f/{number:05}")).collect()
    };
    let (step, files, left_out) = replace_files(&desk.store, &workspace, paths(0));
    assert_eq!((step, files, left_out), (FileStep::Done, MAX_FILES, 5));
    let first = refs(&desk);
    assert_eq!(first.len(), MAX_FILES);
    assert!(first.contains(&format!("{workspace}/f/00000")));
    assert!(!first.contains(&format!("{workspace}/f/{MAX_FILES}")));
    // The limit is for all of them and not for what is new.
    let (.., left_out) = replace_files(&desk.store, &workspace, paths(10));
    assert_eq!(left_out, 5);
    assert_eq!(refs(&desk).len(), MAX_FILES);
    // It took many transactions, so that others could write in between.
    let plan = desk
        .store
        .read(|r| FilePlan::new(r, &workspace, paths(50_000)));
    let mut plan = plan.expect("plans");
    let first = desk.store.write(move |tx| plan.step(tx)).expect("writes");
    assert_eq!(first.value, FileStep::More);
}

/// In the same transaction as the workspace, whichever way that goes.
#[test]
fn files_go_with_their_workspace() {
    for (state, stays) in [
        ("ready", true),
        ("missing", true),
        ("setup_failed", true),
        ("removing", false),
        ("trashed", false),
        ("forgotten", false),
    ] {
        let desk = Desk::new();
        let channel = desk.channel("Somewhere", "");
        let (project, workspace) = desk.project(&channel, "one", "");
        let (_, other) = desk.project(&channel, "two", "");
        let path = Canary::new();
        let name = path.text.replace(' ', "/");
        desk.files(&workspace, &[&name]);
        desk.files(&other, &["src/main.rs"]);

        // Half of a plan was carried out when the workspace went.
        let plan = desk
            .store
            .read(|r| FilePlan::new(r, &workspace, vec![name.clone(), "late.rs".to_owned()]));
        let mut plan = plan.expect("plans");
        let state: &'static str = state;
        desk.change(
            "workspace",
            &workspace,
            vec![("state", To::Value(state.into()))],
        );
        let late = desk.store.write(move |tx| plan.step(tx)).expect("runs");
        assert_eq!(late.value == FileStep::Gone, !stays, "{state}");

        let left = refs(&desk);
        assert_eq!(left.len(), if stays { 3 } else { 1 }, "{state}");
        assert!(left.contains(&format!("{other}/src/main.rs")));
        assert_eq!(desk.find("late").groups.is_empty(), !stays, "{state}");
        let word = name.split('/').next().expect("a word");
        assert_eq!(desk.find(word).groups.is_empty(), !stays, "{state}");

        // Its words are out of the files with the next purge, as for a project.
        let gone = project.clone();
        let purge = desk.store.write(move |tx| {
            let row = [("state", "forgotten".into())];
            let row = RowChange::update("workspace", [("project_id", (&gone).into())], row);
            tx.append(NewEvent::new(Actor::User, "test.purged", "project", &gone).row(row))?;
            tx.purge(Actor::User, [])?;
            Ok::<_, StoreError>(())
        });
        let outcome = purge.expect("purges").purge;
        assert_eq!(outcome, Some(PurgeOutcome::Finished));
        assert_eq!(path.files(desk.path()), [], "{state}");
        assert_eq!(refs(&desk).len(), 1, "named by another column than its id");
        let scope = Scope::Projects(vec![project]);
        assert_eq!(desk.find_in(word, &[SearchKind::File], scope).groups, []);
    }
}
