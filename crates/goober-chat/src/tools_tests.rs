use std::path::Path;

use super::*;
use crate::abilities::{
    WITH_DOCUMENTS, WITH_DOCUMENTS_IF_GIVEN, WITH_FILES, WITH_FILES_IF_GIVEN, WITHOUT_FILES,
};
use crate::rounds::Answer;

const ALL_SETS: [fn() -> ToolSet; 3] = [ToolSet::files, ToolSet::plan, ToolSet::files_and_plan];

/// All there is. A new set or a new tool changes this list, and with it
/// somebody has to say again what its tools can do.
#[test]
fn tool_sets_by_constructor() {
    let files = ["list_files", "read_file", "search_files"];
    let plan = [
        "list_documents",
        "read_document",
        "create_document",
        "edit_document",
    ];
    let names = |set: ToolSet| set.tools().iter().map(|it| it.name()).collect::<Vec<_>>();
    assert_eq!(names(ToolSet::files()), files);
    assert_eq!(names(ToolSet::plan()), plan);
    assert_eq!(
        names(ToolSet::files_and_plan()),
        [&files[..], &plan].concat()
    );
    let has = ALL_SETS.map(|set| (set().has_files(), set().has_documents()));
    assert_eq!(has, [(true, false), (false, true), (true, true)]);
    for tool in ToolSet::files_and_plan().tools() {
        // They look at what the user has. So nothing may come from strangers in
        // the same set, and nothing may leave.
        assert!(!tool.reads_strangers() && !tool.sends_out(), "{tool:?}");
        let writes = [Tool::CreateDocument, Tool::EditDocument].contains(tool);
        assert_eq!(tool.writes_in_goober(), writes, "{tool:?}");
        assert_eq!(tool.reads_private(), !writes, "{tool:?}");
        let is_of_files = ToolSet::files().tools().contains(tool);
        assert_eq!(tool.reads_files(), is_of_files, "{tool:?}");
        assert_eq!(tool.is_of_documents(), !is_of_files, "{tool:?}");
        let limit = if writes { 12 } else { 2 };
        assert_eq!(tool.argument_limit(), limit * 1024, "{tool:?}");
    }

    let source = include_str!("tools.rs");
    // The only ways to get one.
    let body = source.split("impl ToolSet {").nth(1).expect("it is there");
    let body = body.split("\n}\n").next().expect("it ends");
    let makes = body.lines().filter(|line| line.contains("-> Self"));
    let makes: Vec<_> = makes.map(str::trim).collect();
    let all = [
        "pub fn files() -> Self {",
        "pub fn plan() -> Self {",
        "pub fn files_and_plan() -> Self {",
    ];
    assert_eq!(makes, all);
    assert_eq!(body.matches("Self(").count(), ALL_SETS.len());
    // Each question has an answer for each tool, and none for the rest.
    let body = source.split("impl Tool {").nth(1).expect("it is there");
    let body = body.split("\n}\n").next().expect("it ends");
    assert!(!body.contains("_ =>"), "a new tool would get that answer");
}

/// A name is only ever compared in one place, and no other place in the crate
/// makes a tool out of a text.
#[test]
fn a_tool_comes_only_from_its_exact_name() {
    let all = ToolSet::files_and_plan();
    for tool in all.tools() {
        assert_eq!(all.find(tool.name()), Some(*tool));
        for set in ALL_SETS.map(|set| set()) {
            let is_in = set.tools().contains(tool);
            assert_eq!(set.find(tool.name()).is_some(), is_in, "{tool:?}");
        }
    }
    for name in [
        "",
        " ",
        "Read_File",
        "READ_FILE",
        "read_file ",
        " read_file",
        "read_files",
        "read",
        "read-file",
        "readfile",
        "functions.read_file",
        "read_\u{fb01}le",
        "re\u{430}d_file",
        "bash",
        "web_search",
        "save_document",
        "take_document",
        "edit_documents",
        "delete_document",
    ] {
        assert_eq!(all.find(name), None, "{name:?}");
    }
    let mut found = Vec::new();
    for (name, text) in sources() {
        let code = text.split("#[cfg(test)]\nmod tests {").next();
        let code = code.unwrap_or_default();
        // The names themselves, and where one is looked up.
        let has = |text: &str| code.contains(text);
        let names = all.tools().iter().map(|it| format!("\"{}\"", it.name()));
        let names = names.filter(|name| has(name)).count();
        if names > 0 || has("set.find(") || has("it.name() == name") {
            found.push(name);
        }
    }
    found.sort();
    // In the first one it is what the program of a plan asks for. That does nothing by
    // itself: it has to be a call of the model's, and those are read in the second.
    assert_eq!(found, ["channel.rs", "rounds.rs", "tools.rs"]);
}

fn sources() -> Vec<(String, String)> {
    fn look(folder: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(folder).expect("the sources") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().expect("a name").to_string_lossy();
            if path.is_dir() {
                look(&path, found);
            } else if !name.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).expect("text");
                found.push((name.into_owned(), text));
            }
        }
    }
    let mut found = Vec::new();
    look(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    found
}

#[test]
fn arguments_are_what_the_description_says() {
    let read = |text: &str| Tool::ReadFile.arguments(text);
    let list = |text: &str| Tool::ListFiles.arguments(text);
    let file = |path: &str| ReadFile {
        repository: None,
        path: path.to_owned(),
        from_line: None,
        lines: None,
    };
    let of = |it| Some(Arguments::ReadFile(it));
    assert_eq!(read(r#"{"path":"a/b.rs"}"#), of(file("a/b.rs")));
    let null = r#"{"repository":null,"path":"a","from_line":null,"lines":null}"#;
    assert_eq!(read(null), of(file("a")), "null is left out");
    let all = r#" { "lines": 20, "from_line": 7, "path": "a", "repository": "app" } "#;
    let all = read(all).expect("in any order");
    assert_eq!(
        serde_json::to_string(&all).expect("JSON"),
        r#"{"repository":"app","path":"a","from_line":7,"lines":20}"#,
        "written anew"
    );
    let nothing = ListFiles {
        repository: None,
        path: None,
    };
    for text in ["", " \n", "{}", r#"{"path":null}"#] {
        assert_eq!(list(text), Some(Arguments::ListFiles(nothing.clone())));
    }
    for text in [
        "",
        "{}",
        "null",
        r#""a""#,
        r#"{"path":7}"#,
        r#"{"path":["a"]}"#,
        r#"{"path":"a","lines":-1}"#,
        r#"{"path":"a","lines":1.5}"#,
        r#"{"path":"a","lines":"20"}"#,
        r#"{"path":"a","lines":4294967296}"#,
        r#"{"path":"a","command":"rm"}"#,
        r#"{"path":"a","path":"b"}"#,
        r#"{"path":"a"} {"path":"b"}"#,
        r#"{"path":"a""#,
        r#"{path:"a"}"#,
        r#"{"path":"\ud800"}"#,
        "[]",
        r#"["app","a",1,2]"#,
    ] {
        assert_eq!(read(text), None, "{text}");
    }

    let search = |text: &str| Tool::SearchFiles.arguments(text);
    let found = SearchFiles {
        repository: None,
        query: "a.*b".to_owned(),
        path: None,
    };
    let null = r#"{"query":"a.*b","path":null,"repository":null}"#;
    assert_eq!(search(null), Some(Arguments::SearchFiles(found)));
    for text in [
        "",
        "{}",
        r#"{"path":"a"}"#,
        r#"{"query":7}"#,
        r#"{"query":"a","regex":true}"#,
    ] {
        assert_eq!(search(text), None, "{text}");
    }

    // The same names, the same that is needed, and nothing else.
    for tool in ToolSet::files_and_plan().tools() {
        let takes = tool.parameters();
        assert_eq!(takes["additionalProperties"], json!(false));
        let mut sample = json!({});
        for (name, property) in takes["properties"].as_object().expect("some") {
            assert!(property["description"].is_string(), "{name}");
            sample[name] = match property["type"].as_str() {
                Some("string") => json!("a"),
                Some("integer") => json!(1),
                Some("array") => {
                    let edit = &property["items"];
                    assert_eq!(edit["additionalProperties"], json!(false));
                    let names = edit["properties"].as_object().expect("some").keys();
                    assert_eq!(names.collect::<Vec<_>>(), ["append", "new", "old"]);
                    json!([{"old": "a", "new": "b"}, {"append": "c"}])
                }
                other => panic!("{other:?}"),
            };
        }
        let read = tool.arguments(&sample.to_string()).expect("all of them");
        assert_eq!(serde_json::to_value(&read).expect("JSON"), sample);
        for name in sample.as_object().expect("some").keys() {
            let mut without = sample.clone();
            without.as_object_mut().expect("some").remove(name);
            let needed = takes["required"].as_array().expect("a list");
            let needed = needed.contains(&json!(name));
            let read = tool.arguments(&without.to_string());
            assert_eq!(read.is_none(), needed, "{name}");
        }
    }
}

/// An edit is one of two things. Some models fill in every field, and that is
/// understood as long as it can only mean one of them.
#[test]
fn an_edit_is_read_in_one_way() {
    let read = |edit: &str| {
        let text = format!(r#"{{"id":"a","base_version":2,"edits":[{edit}]}}"#);
        match Tool::EditDocument.arguments(&text) {
            Some(Arguments::EditDocument(mut asks)) => asks.edits.pop(),
            None => None,
            other => panic!("{other:?}"),
        }
    };
    let replace = |old: &str, new: &str| {
        let (old, new) = (old.to_owned(), new.to_owned());
        Some(DocumentEdit::Replace { old, new })
    };
    let append = |append: &str| {
        let append = append.to_owned();
        Some(DocumentEdit::Append { append })
    };
    assert_eq!(read(r#"{"old":"a","new":"b"}"#), replace("a", "b"));
    assert_eq!(read(r#"{"old":"a","new":""}"#), replace("a", ""));
    assert_eq!(
        read(r#"{"old":"a","new":"b","append":""}"#),
        replace("a", "b")
    );
    assert_eq!(
        read(r#"{"old":"a","new":"","append":null}"#),
        replace("a", "")
    );
    assert_eq!(read(r#"{"append":"c"}"#), append("c"));
    assert_eq!(read(r#"{"old":"","new":"","append":"c"}"#), append("c"));
    assert_eq!(read(r#"{"old":null,"new":null,"append":"c"}"#), append("c"));
    for neither in [
        "{}",
        r#"{"old":"a"}"#,
        r#"{"old":"a","new":null}"#,
        r#"{"new":"b"}"#,
        r#"{"old":"","new":"b"}"#,
        r#"{"old":"a","new":"b","append":"c"}"#,
        r#"{"new":"b","append":"c"}"#,
        r#"{"append":""}"#,
        r#"{"append":"c","at":1}"#,
        r#"{"append":7}"#,
        r#""c""#,
    ] {
        assert_eq!(read(neither), None, "{neither}");
    }
    // One that makes no sense takes the others of its call with it.
    let both = r#"{"id":"a","base_version":2,"edits":[{"append":"c"},{"old":"a"}]}"#;
    assert_eq!(Tool::EditDocument.arguments(both), None);
    let written = [replace("aaaa", "bb"), append("ccc")].map(|it| it.expect("one").written());
    assert_eq!(written, [2, 3]);
}

/// An agent is told of the tools that it has, by their names and no others, and
/// never how many there are.
#[test]
fn texts_name_the_tools_of_the_set() {
    let named = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        let words = words.filter(|word| word.contains('_'));
        words.map(str::to_owned).collect()
    };
    let names = |set: ToolSet| set.tools().iter().map(|it| it.name()).collect::<Vec<_>>();
    for text in [WITH_FILES, WITH_FILES_IF_GIVEN] {
        assert_eq!(named(text), names(ToolSet::files()));
    }
    for text in [WITH_DOCUMENTS, WITH_DOCUMENTS_IF_GIVEN] {
        assert_eq!(named(text), names(ToolSet::plan()));
    }
    assert!(named(WITHOUT_FILES).is_empty() && named(LAST).is_empty());
    for text in [
        WITH_FILES,
        WITH_FILES_IF_GIVEN,
        WITHOUT_FILES,
        WITH_DOCUMENTS,
        WITH_DOCUMENTS_IF_GIVEN,
        LAST,
    ] {
        for number in ["one tool", "two tools", "three tools", "both tools"] {
            assert!(!text.contains(number), "{number}");
        }
    }
    // From the app, so that no file can say it.
    let last = last();
    assert!(last.starts_with("[Goober]: ") && last.ends_with(".\n"));
}

/// What the documents promise. The second one is not only a description: whoever
/// wants to change it has to have it looked at first.
#[test]
fn documents_say_what_tools_can_do() {
    let words = |text: &str| -> String {
        let lines = text.lines().map(|line| line.trim_start_matches("//!"));
        let words = lines.flat_map(str::split_whitespace);
        words.collect::<Vec<_>>().join(" ")
    };
    let security = words(include_str!("../../../docs/SECURITY.md"));
    let architecture = words(include_str!("../../../docs/ARCHITECTURE.md"));
    let litellm = words(include_str!("../../../docs/LITELLM.md"));
    let header = words(include_str!("lib.rs"));
    for promise in [
        "chat agents having no tools that start a program or change a file",
        "They look at [files of the project](#agents-reading-files), or read and write [plan \
         documents](#agents-and-plan-documents), which Goober keeps.",
        "no chat agent having a tool that sends anything to anybody but the agent's own provider",
        "A change of that needs a security review first",
        "never in the text of a reply",
    ] {
        assert!(security.contains(promise), "{promise}");
    }
    assert!(architecture.contains("Agents have no tools that start a program or change a file"));
    assert!(header.contains(
        "none of them starts a program, changes a file or sends anything to anybody but the \
         agent's own provider"
    ));
    // Nobody says that there are none, without what kind is meant.
    for (name, text) in [
        ("SECURITY.md", &security),
        ("ARCHITECTURE.md", &architecture),
        ("LITELLM.md", &litellm),
        ("lib.rs", &header),
    ] {
        for (at, found) in text.match_indices("no tools") {
            let rest = &text[at + found.len()..];
            let meant = rest.starts_with(" that start a program or change a file");
            assert!(meant, "{name}: no tools{rest:.40}");
        }
    }
    // And the way out for the models that can't.
    assert!(litellm.contains("the same model behind a LiteLLM proxy may be able to"));
}

#[test]
fn what_happened_goes_first() {
    use Support::{No, Unknown, Yes};
    for (happened, listed, said, is) in [
        (None, Unknown, None, Unknown),
        (None, Unknown, Some(true), Unknown),
        (None, Unknown, Some(false), No),
        (None, Yes, None, Yes),
        (None, Yes, Some(false), Yes),
        (None, No, Some(true), No),
        (Some(true), No, Some(false), Yes),
        (Some(false), Yes, Some(true), No),
        (Some(true), Unknown, Some(false), Yes),
        (Some(false), Unknown, Some(true), No),
    ] {
        let of = Support::of(happened, listed, said);
        assert_eq!(of, is, "{happened:?} {listed:?} {said:?}");
    }
}

#[test]
fn a_reply_has_room_for_so_much() {
    let ask = |calls: usize| {
        let calls = vec![("read_file", r#"{"path":"a"}"#); calls];
        Asked::scripted("", &calls).expect("calls")
    };
    let ids = |calls: usize| 2 * calls * "goober001".len();
    let round = |calls: usize, bytes| {
        let answers = vec![Answer::new("a".repeat(bytes)); calls];
        ask(calls).answered(answers)
    };
    let new = Room::new(Some(200_000));
    assert_eq!((new.rounds, new.text), (10, 128 * 1024));
    assert_eq!(Room::new(None).text, 64 * 1024, "an unknown size");
    assert_eq!(new.per_call(&ask(1)), Some(TEXT_PER_CALL));
    // All that fits into a round fits into the four answers of it.
    let each = new.per_call(&ask(4)).expect("room");
    assert_eq!(each, (TEXT_PER_ROUND - ids(4)) / 4);
    let left = new.after(&round(4, each)).expect("fits");
    assert_eq!(left.rounds, 9);
    assert!(left.text >= new.text - TEXT_PER_ROUND);
    assert_eq!(new.after(&round(4, each + 1)), None, "more than was said");

    let mut room = new;
    let mut rounds = 0;
    while let Some(each) = room.per_call(&ask(4)) {
        room = room.after(&round(4, each)).expect("fits");
        rounds += 1;
    }
    assert_eq!(rounds, 2, "the text is what ends it");
    let mut room = new;
    let mut rounds = 0;
    while let Some(each) = room.per_call(&ask(1)) {
        assert_eq!(each, TEXT_PER_CALL);
        room = room.after(&round(1, 10)).expect("fits");
        rounds += 1;
    }
    assert_eq!(rounds, ROUNDS_PER_REPLY);
    assert_eq!(room.after(&round(1, 10)), None);
    let tight = Room {
        rounds: 3,
        text: LEAST_PER_CALL,
    };
    assert_eq!(tight.per_call(&ask(1)), None, "not worth a request");

    // That is known before the request, and not only once the agent has asked.
    assert!(tight.is_used_up());
    assert!(Room { rounds: 0, ..new }.is_used_up());
    let enough = Room {
        rounds: 1,
        text: LEAST_PER_CALL + ids(1),
    };
    assert_eq!(enough.per_call(&ask(1)), Some(LEAST_PER_CALL));
    assert!(!enough.is_used_up());
}
