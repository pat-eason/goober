use std::path::Path;

use super::*;
use crate::abilities::{WITH_FILES, WITH_FILES_IF_GIVEN, WITHOUT_FILES};
use crate::rounds::Answer;

/// All there is. A new set or a new tool changes this list, and with it
/// somebody has to say again what its tools can do.
#[test]
fn tool_sets_by_constructor() {
    let files = ToolSet::files();
    let names: Vec<_> = files.tools().iter().map(|it| it.name()).collect();
    assert_eq!(names, ["list_files", "read_file", "search_files"]);
    for tool in files.tools() {
        // They look at what the user has. So nothing may come from strangers in
        // the same set, and nothing may leave.
        assert!(tool.reads_private());
        assert!(!tool.reads_strangers());
        assert!(!tool.sends_out());
        assert!(!tool.writes_in_goober());
        assert_eq!(tool.argument_limit(), 2 * 1024);
    }

    let source = include_str!("tools.rs");
    // The one way to get one.
    let body = source.split("impl ToolSet {").nth(1).expect("it is there");
    let body = body.split("\n}\n").next().expect("it ends");
    let makes = body.lines().filter(|line| line.contains("-> Self"));
    let makes: Vec<_> = makes.map(str::trim).collect();
    assert_eq!(makes, ["pub fn files() -> Self {"]);
    assert_eq!(body.matches("Self(").count(), 1);
    // Each question has an answer for each tool, and none for the rest.
    let body = source.split("impl Tool {").nth(1).expect("it is there");
    let body = body.split("\n}\n").next().expect("it ends");
    assert!(!body.contains("_ =>"), "a new tool would get that answer");
}

/// A name is only ever compared in one place, and no other place in the crate
/// makes a tool out of a text.
#[test]
fn a_tool_comes_only_from_its_exact_name() {
    let files = ToolSet::files();
    for tool in files.tools() {
        assert_eq!(files.find(tool.name()), Some(*tool));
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
    ] {
        assert_eq!(files.find(name), None, "{name:?}");
    }
    let mut found = Vec::new();
    for (name, text) in sources() {
        let code = text.split("#[cfg(test)]\nmod tests {").next();
        let code = code.unwrap_or_default();
        // The names themselves, and where one is looked up.
        let has = |text: &str| code.contains(text);
        if has("\"read_file\"") || has("set.find(") || has("it.name() == name") {
            found.push(name);
        }
    }
    found.sort();
    assert_eq!(found, ["rounds.rs", "tools.rs"]);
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
    for tool in ToolSet::files().tools() {
        let takes = tool.parameters();
        assert_eq!(takes["additionalProperties"], json!(false));
        let mut sample = json!({});
        for (name, property) in takes["properties"].as_object().expect("some") {
            assert!(property["description"].is_string(), "{name}");
            sample[name] = match property["type"].as_str() {
                Some("string") => json!("a"),
                Some("integer") => json!(1),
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

/// An agent is told of the tools that it has, by their names and no others, and
/// never how many there are.
#[test]
fn texts_name_the_tools_of_the_set() {
    let named = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        let words = words.filter(|word| word.contains('_'));
        words.map(str::to_owned).collect()
    };
    let names: Vec<_> = ToolSet::files()
        .tools()
        .iter()
        .map(|it| it.name())
        .collect();
    assert_eq!(named(WITH_FILES), names);
    assert_eq!(named(WITH_FILES_IF_GIVEN), names);
    assert!(named(WITHOUT_FILES).is_empty() && named(LAST).is_empty());
    for text in [WITH_FILES, WITH_FILES_IF_GIVEN, WITHOUT_FILES, LAST] {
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
        "chat agents having no tools that start a program or change anything",
        "no chat agent having a tool that sends anything to anybody but the agent's own provider",
        "A change of that needs a security review first",
        "never in the text of a reply",
    ] {
        assert!(security.contains(promise), "{promise}");
    }
    assert!(architecture.contains("Agents have no tools that start a program or change anything"));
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
            let meant = rest.starts_with(" that start a program or change anything");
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
