//! Every home folder here is made for the test, with skills written by hand.

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;
use crate::keys::MASK;
use crate::limits::SKILLS;
use crate::testing::{pipe, temp_dir, write};

thread_local! {
    static TOUCHED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Called for everything that is opened or listed.
pub(super) fn touched(path: &str) {
    TOUCHED.with_borrow_mut(|all| all.push(path.to_owned()));
}

fn all_touched() -> Vec<String> {
    let mut all = TOUCHED.take();
    all.sort_unstable();
    all
}

const KEY: &str = "sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn list(shelves: &Shelves<'_>) -> Skills {
    shelves.list(&mut SKILLS.clone())
}

fn names(found: &Skills) -> Vec<(&str, Place)> {
    let all = found.skills.iter();
    all.map(|it| (it.name.as_str(), it.place)).collect()
}

fn read(shelves: &Shelves<'_>, place: Place, name: &str) -> Result<String, NoSkill> {
    shelves.read(place, name).map(|it| it.text)
}

/// Things that are in such folders beside the skills.
fn others(real: &Path) {
    for path in [
        ".claude/projects/one/talk.jsonl",
        ".claude/plugins/some/skills/plugged/SKILL.md",
        ".claude/agents/helper.md",
        ".claude/CLAUDE.md",
        ".claude/history.jsonl",
        ".codex/config.toml",
        ".codex/sessions/one.md",
        ".codex/rules/some.md",
        ".agents/plugins/x/SKILL.md",
        ".agents/notes.md",
    ] {
        write(&real.join(path), "not a skill");
    }
}

/// SL-1. What is beside the places is neither opened nor listed, and a name can't
/// lead there.
#[test]
fn only_the_listed_places_are_looked_at() {
    let (_dir, real) = temp_dir();
    others(&real);
    write(&real.join(".claude/skills/plan/SKILL.md"), "Plan it.");
    write(&real.join(".claude/skills/plan/more.md"), "More.");
    write(&real.join(".claude/skills/loose.md"), "Not one.");
    write(&real.join(".claude/commands/fix.md"), "Fix it.");
    write(&real.join(".claude/commands/web/page.md"), "Make one.");
    write(&real.join(".claude/commands/web/page.txt"), "Not one.");
    write(&real.join(".agents/skills/sort/SKILL.md"), "Sort it.");
    write(&real.join(".codex/skills/test/SKILL.md"), "Test it.");
    write(&real.join(".codex/skills/.system/x/SKILL.md"), "Theirs.");
    write(&real.join(".codex/prompts/ask.md"), "Ask.");
    write(&real.join(".codex/prompts/deep/no.md"), "Not one.");
    let everywhere = [
        ("fix", Place::ClaudeCommands),
        ("plan", Place::ClaudeSkills),
        ("sort", Place::AgentsSkills),
        ("test", Place::CodexSkills),
        ("web:page", Place::ClaudeCommands),
    ];
    let of_the_user = [&[("ask", Place::CodexPrompts)], &everywhere[..]].concat();
    let opened = [
        ".agents/skills",
        ".agents/skills/sort/SKILL.md",
        ".claude/commands",
        ".claude/commands/fix.md",
        ".claude/commands/web",
        ".claude/commands/web/page.md",
        ".claude/skills",
        ".claude/skills/plan/SKILL.md",
        ".codex/skills",
        ".codex/skills/test/SKILL.md",
    ];

    let root = Root::open(&real).expect("opens");
    let project = Shelves::of_project(&root);
    all_touched();
    assert_eq!(names(&list(&project)), everywhere);
    assert_eq!(all_touched(), opened);
    let user = Shelves::of_user(&real);
    assert_eq!(all_touched(), [""; 0]);
    assert_eq!(names(&list(&user)), of_the_user);
    let mut opened: Vec<_> = opened.to_vec();
    opened.extend([".codex/prompts", ".codex/prompts/ask.md"]);
    opened.sort_unstable();
    assert_eq!(all_touched(), opened);

    for shelves in [&project, &user] {
        let page = read(shelves, Place::ClaudeCommands, "web:page");
        assert_eq!(page.as_deref(), Ok("Make one."));
        assert_eq!(all_touched(), [".claude/commands/web/page.md"]);
        for name in [
            "",
            ".",
            "..",
            "../projects",
            "..:..:projects",
            "web:..:fix",
            "../../agents/helper",
            "web/page",
            "/etc/hosts",
            ".system",
            ".system:x",
            "plan/more",
            "a b",
            "-x",
            "plan\0",
            "a:b:c:d:e",
            &"x".repeat(SKILL_NAME + 1),
        ] {
            for shelf in &PLACES {
                let found = read(shelves, shelf.place, name);
                assert_eq!(found, Err(NoSkill::NotFound), "{name:?}");
            }
        }
        // None of those is even tried.
        assert_eq!(all_touched(), [""; 0]);
    }
    // A project has no such place.
    let ask = read(&project, Place::CodexPrompts, "ask");
    assert_eq!(ask, Err(NoSkill::NotFound));
    assert_eq!(all_touched(), [""; 0]);
}

/// SL-1 as the system sees it: nobody may list these folders, and it works.
#[test]
fn the_folders_above_need_not_be_readable() {
    let (_dir, real) = temp_dir();
    others(&real);
    write(&real.join(".claude/skills/plan/SKILL.md"), "Plan it.");
    write(&real.join(".codex/prompts/ask.md"), "Ask.");
    let mode = |mode| {
        for folder in THEIRS {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(real.join(folder), mode).expect("mode");
        }
    };
    mode(0o100);
    let user = Shelves::of_user(&real);
    let found = list(&user);
    let text = read(&user, Place::CodexPrompts, "ask");
    mode(0o700);
    assert_eq!(
        names(&found),
        [("ask", Place::CodexPrompts), ("plan", Place::ClaudeSkills)]
    );
    assert_eq!((found.left_out, text.as_deref()), (0, Ok("Ask.")));
}

/// SL-2. In a project no link counts, wherever it leads.
#[test]
fn no_link_leads_out_of_a_project() {
    let (_dir, real) = temp_dir();
    let project = real.join("project");
    write(&real.join("outside/SKILL.md"), "From outside.");
    write(&real.join("outside/fix.md"), "From outside.");
    write(&project.join("near/SKILL.md"), "Near.");
    let skills = project.join(".claude/skills");
    write(&skills.join("good/SKILL.md"), "Good.");
    fs::create_dir_all(skills.join("file")).expect("create");
    fs::create_dir_all(project.join(".claude/commands")).expect("create");
    fs::create_dir_all(project.join(".agents")).expect("create");
    symlink(real.join("outside"), skills.join("folder")).expect("link");
    symlink("../../near", skills.join("near")).expect("link");
    symlink(real.join("outside/SKILL.md"), skills.join("file/SKILL.md")).expect("link");
    let command = project.join(".claude/commands/fix.md");
    symlink(real.join("outside/fix.md"), command).expect("link");
    symlink(real.join("outside"), project.join(".agents/skills")).expect("link");

    let root = Root::open(&project).expect("opens");
    let shelves = Shelves::of_project(&root);
    let found = list(&shelves);
    assert_eq!(names(&found), [("good", Place::ClaudeSkills)]);
    assert_eq!(found.left_out, 5);
    for (place, name) in [
        (Place::ClaudeSkills, "folder"),
        (Place::ClaudeSkills, "near"),
        (Place::ClaudeSkills, "file"),
        (Place::ClaudeCommands, "fix"),
        (Place::AgentsSkills, "outside"),
    ] {
        assert_eq!(read(&shelves, place, name), Err(NoSkill::Unreadable));
    }
}

/// SL-2. The user's own can be anywhere, but it has to be what it is called, and
/// nothing that a tool keeps for itself.
#[test]
fn a_skill_of_the_users_own_can_be_behind_a_link() {
    let (_dir, real) = temp_dir();
    others(&real);
    let mine = real.join("settings/skills");
    write(&mine.join("plan/SKILL.md"), "Plan it.");
    write(&mine.join("apart/SKILL.md"), "Apart.");
    write(&mine.join("ask.md"), "Ask.");
    write(&real.join("settings/notes.txt"), "Not a skill.");
    write(&real.join(".ssh/SKILL.md"), "Not a skill.");
    write(&real.join(".agents/skills/shared/SKILL.md"), "Shared.");
    let skills = real.join(".claude/skills");
    for folder in ["file", "name"] {
        fs::create_dir_all(skills.join(folder)).expect("create");
    }
    for (to, from) in [
        (mine.join("plan"), "plan"),
        (mine.join("apart/SKILL.md"), "file/SKILL.md"),
        (real.join(".agents/skills/shared"), "shared"),
        // None of these.
        (real.join("settings/notes.txt"), "name/SKILL.md"),
        (real.join(".ssh"), "ssh"),
        (real.join(".claude/plugins/some/skills/plugged"), "plugged"),
        (real.join(".agents/plugins/x"), "x"),
        (real.join("gone"), "gone"),
    ] {
        symlink(to, skills.join(from)).expect("link");
    }
    fs::create_dir_all(real.join(".codex/prompts")).expect("create");
    symlink(mine.join("ask.md"), real.join(".codex/prompts/ask.md")).expect("link");
    symlink(mine.join("ask.md"), real.join(".codex/prompts/other.md")).expect("link");

    let shelves = Shelves::of_user(&real);
    let found = list(&shelves);
    assert_eq!(
        names(&found),
        [
            ("ask", Place::CodexPrompts),
            ("file", Place::ClaudeSkills),
            ("plan", Place::ClaudeSkills),
            // Two ways to one file are one skill.
            ("shared", Place::ClaudeSkills),
        ]
    );
    assert_eq!(found.left_out, 5);
    let text = |name| read(&shelves, Place::ClaudeSkills, name);
    assert_eq!(text("plan").as_deref(), Ok("Plan it."));
    assert_eq!(text("file").as_deref(), Ok("Apart."));
    for (name, why) in [
        ("name", NoSkill::Unreadable),
        ("ssh", NoSkill::Kept),
        ("plugged", NoSkill::Unreadable),
        ("x", NoSkill::Unreadable),
        ("gone", NoSkill::NotFound),
    ] {
        assert_eq!(text(name), Err(why), "{name}");
    }

    // All of it can be somewhere else, as many people have it.
    let (_dir, home) = temp_dir();
    symlink(real.join("settings"), home.join(".claude")).expect("link");
    let found = list(&Shelves::of_user(&home));
    assert_eq!(
        names(&found),
        [
            ("apart", Place::ClaudeSkills),
            ("plan", Place::ClaudeSkills)
        ]
    );
}

/// SL-1. A whole place can be a link too, as in many people's settings. But then it
/// leads neither to what the tools keep for themselves nor to a folder around that,
/// by none of its names.
#[test]
fn a_place_that_is_a_link_opens_nothing_of_the_tools() {
    let home = || {
        let (dir, real) = temp_dir();
        others(&real);
        write(&real.join(".agents/skills/shared/SKILL.md"), "Shared.");
        write(&real.join(".claude/memory/note.md"), "Not a skill.");
        write(&real.join("settings/claude/skills/plan/SKILL.md"), "Plan.");
        write(&real.join("settings/claude/commands/fix.md"), "Fix.");
        write(&real.join("notes.md"), "Not a skill.");
        (dir, real)
    };
    // The folder on the left is a link to the one on the right.
    let linked = |from: &str, to: &Path| {
        let (dir, real) = home();
        symlink(real.join(to), real.join(from)).expect("link");
        (dir, real)
    };
    for (from, to) in [
        (".claude/commands", ".claude"),
        (".claude/commands", ".claude/memory"),
        (".claude/commands", ".codex"),
        (".claude/commands", ".codex/sessions"),
        (".claude/commands", ""),
        (".claude/commands", ".."),
        (".claude/skills", ".claude/plugins/some/skills"),
        (".claude/skills", ".agents"),
        (".codex/prompts", ".codex/rules"),
        (".codex/skills", ".agents/plugins"),
    ] {
        let (_dir, real) = linked(from, Path::new(to));
        // The second name that the drive has for the same folder.
        let other = Path::new("/System/Volumes/Data").join(real.strip_prefix("/").expect("is one"));
        let mut homes = vec![real.clone()];
        if other.exists() {
            fs::remove_file(real.join(from)).expect("remove");
            symlink(other.join(to), real.join(from)).expect("link");
            homes.push(real.clone());
        }
        for home in homes {
            let user = Shelves::of_user(&home);
            all_touched();
            let found = list(&user);
            let shared = [("shared", Place::AgentsSkills)];
            assert_eq!(names(&found), shared, "{from} to {to:?}");
            assert_eq!(found.left_out, 1, "{from} to {to:?}");
            assert!(
                !all_touched()
                    .iter()
                    .any(|it| it.starts_with(&format!("{from}/")))
            );
            for (place, name) in [
                (Place::ClaudeCommands, "CLAUDE"),
                (Place::ClaudeCommands, "agents:helper"),
                (Place::ClaudeCommands, "note"),
                (Place::ClaudeCommands, "one"),
                (Place::ClaudeCommands, "notes"),
                (Place::ClaudeSkills, "plugged"),
                (Place::CodexPrompts, "some"),
                (Place::CodexSkills, "x"),
            ] {
                let read = read(&user, place, name);
                assert!(read.is_err(), "{from} to {to:?}: {name}");
            }
        }
    }

    // Another place is one, and so is a folder of the user's own.
    for (from, to, there) in [
        (
            ".claude/skills",
            ".agents/skills",
            ("shared", Place::ClaudeSkills),
        ),
        (
            ".claude/skills",
            "settings/claude/skills",
            ("plan", Place::ClaudeSkills),
        ),
        (
            ".claude/commands",
            "settings/claude/commands",
            ("fix", Place::ClaudeCommands),
        ),
    ] {
        let (_dir, real) = linked(from, Path::new(to));
        let user = Shelves::of_user(&real);
        let found = list(&user);
        assert!(names(&found).contains(&there), "{from} to {to}");
        assert_eq!(found.left_out, 0, "{from} to {to}");
        assert!(read(&user, there.1, there.0).is_ok(), "{from} to {to}");
    }

    // Where a tool has all of its settings in the user's folder, that is the tool's.
    let (_dir, real) = home();
    fs::rename(real.join(".claude"), real.join("settings/claude/all")).expect("move");
    symlink(real.join("settings/claude/all"), real.join(".claude")).expect("link");
    for to in ["settings/claude/all", "settings/claude", "settings"] {
        let link = real.join(".codex/prompts");
        symlink(real.join(to), &link).expect("link");
        let found = list(&Shelves::of_user(&real));
        fs::remove_file(link).expect("remove");
        assert_eq!(names(&found), [("shared", Place::AgentsSkills)], "{to}");
        assert_eq!(found.left_out, 1, "{to}");
    }
}

/// Four letters take up room and show nothing. With one of them a project could have
/// a skill that looks like one of the user's.
#[test]
fn a_name_shows_all_of_its_characters() {
    let (_dir, real) = temp_dir();
    let skills = real.join(".claude/skills");
    write(&skills.join("plan/SKILL.md"), "x");
    write(&skills.join("gie\u{df}en/SKILL.md"), "x");
    for unseen in UNSEEN {
        for name in [format!("plan{unseen}"), format!("{unseen}plan")] {
            write(&skills.join(&name).join("SKILL.md"), "x");
            let command = real.join(".claude/commands").join(&name);
            write(&command.join("fix.md"), "x");
            let user = Shelves::of_user(&real);
            let found = read(&user, Place::ClaudeSkills, &name);
            assert_eq!(found, Err(NoSkill::NotFound));
        }
    }
    let found = list(&Shelves::of_user(&real));
    let there: Vec<_> = found.skills.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(there, ["gie\u{df}en", "plan"]);
    assert_eq!(found.left_out, 4 * UNSEEN.len());
}

/// SL-2. A pipe would keep whoever opens it waiting, and a device has no end.
#[test]
fn only_an_ordinary_text_of_some_length_is_read() {
    let (_dir, real) = temp_dir();
    let skills = real.join(".claude/skills");
    let most = usize::try_from(SKILL_BYTES).expect("fits");
    write(&skills.join("most/SKILL.md"), "x".repeat(most));
    write(&skills.join("more/SKILL.md"), "x".repeat(most + 1));
    write(&skills.join("latin/SKILL.md"), b"caf\xe9".as_slice());
    write(&skills.join("binary/SKILL.md"), b"a\0b".as_slice());
    fs::create_dir_all(skills.join("folder/SKILL.md")).expect("create");
    fs::create_dir_all(skills.join("pipe")).expect("create");
    pipe(&skills.join("pipe/SKILL.md"));
    fs::create_dir_all(skills.join("device")).expect("create");
    symlink("/dev/zero", skills.join("device/SKILL.md")).expect("link");
    fs::create_dir_all(real.join(".claude/commands")).expect("create");
    pipe(&real.join(".claude/commands/pipe.md"));
    // A letter lies across the end of what a list reads.
    let long = format!("---\ndescription: long\n---\n{}", "\u{e9}".repeat(20_000));
    write(&skills.join("letters/SKILL.md"), &long);

    let root = Root::open(&real).expect("opens");
    for shelves in [Shelves::of_project(&root), Shelves::of_user(&real)] {
        let found = list(&shelves);
        let there: Vec<_> = found.skills.iter().map(|it| it.name.as_str()).collect();
        // One that is too long is there, so that somebody can be told why.
        assert_eq!(there, ["letters", "more", "most"]);
        assert_eq!(found.left_out, 6);
        assert_eq!(found.skills[1].bytes, SKILL_BYTES + 1);
        let text = |name| read(&shelves, Place::ClaudeSkills, name);
        assert_eq!(text("most").map(|it| it.len()), Ok(most));
        assert_eq!(text("letters").as_deref(), Ok(&*long));
        for (name, why) in [
            ("more", NoSkill::TooLarge),
            ("latin", NoSkill::NotText),
            ("binary", NoSkill::NotText),
            ("folder", NoSkill::Unreadable),
            ("pipe", NoSkill::Unreadable),
            ("device", NoSkill::Unreadable),
        ] {
            assert_eq!(text(name), Err(why), "{name}");
        }
    }
}

/// SL-3. In the text and in what a list says of it.
#[test]
fn what_looks_like_a_key_is_hidden() {
    let (_dir, real) = temp_dir();
    let skills = real.join(".claude/skills");
    let text = format!("---\ndescription: use {KEY}\n---\ncurl -H 'x-api-key: {KEY}'\n");
    write(&skills.join("call/SKILL.md"), &text);
    let begin = format!("-----BEGIN {}-----", "RSA PRIVATE KEY");
    let private = format!("{begin}\n{}\n", "QUJD".repeat(16));
    write(&skills.join("near/SKILL.md"), &private);
    let far = format!("Go.\n{}\n{private}", "word ".repeat(5_000));
    write(&skills.join("far/SKILL.md"), far);
    // Only the start of it is in what a list reads.
    let before = SKILL_HEAD - "description: ".len() - 20;
    let cut = format!("{}\ndescription: {KEY}\n", "x".repeat(before));
    write(&skills.join("cut/SKILL.md"), format!("---\n{cut}---\n"));

    let root = Root::open(&real).expect("opens");
    for shelves in [Shelves::of_project(&root), Shelves::of_user(&real)] {
        let found = list(&shelves);
        assert!(!format!("{found:?}").contains("sk-ant"), "{found:?}");
        let there: Vec<_> = found.skills.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(there, ["call", "cut", "far"]);
        assert_eq!(found.left_out, 1);
        let about = found.skills[0].about.description.as_deref();
        assert_eq!(about, Some(&*format!("use {MASK}")));
        let call = shelves.read(Place::ClaudeSkills, "call").expect("reads");
        assert_eq!((call.text, call.keys), (text.replace(KEY, MASK), 2));
        for name in ["near", "far"] {
            let found = read(&shelves, Place::ClaudeSkills, name);
            assert_eq!(found, Err(NoSkill::Kept));
        }
    }
}

/// SL-7. However many there are.
#[test]
fn a_list_opens_only_so_many() {
    let (_dir, real) = temp_dir();
    for number in 0..SKILLS + 20 {
        let path = format!(".claude/skills/s{number:03}/SKILL.md");
        write(&real.join(path), "---\ndescription: One of many.\n---\n");
    }
    for number in 0..SKILL_FOLDERS + 20 {
        let path = format!(".claude/commands/f{number:03}/x.md");
        write(&real.join(path), "x");
    }
    let root = Root::open(&real).expect("opens");
    for shelves in [Shelves::of_project(&root), Shelves::of_user(&real)] {
        all_touched();
        let mut most = SKILLS;
        let found = shelves.list(&mut most);
        assert_eq!((found.skills.len(), most), (SKILLS, 0));
        assert!(found.truncated);
        let (files, folders): (Vec<_>, Vec<_>) =
            all_touched().into_iter().partition(|it| it.ends_with(END));
        assert_eq!(files.len(), SKILLS);
        assert!(folders.len() <= SKILL_FOLDERS);
        // The next one has nothing left to spend.
        let next = shelves.list(&mut most);
        assert_eq!((next.skills.len(), next.truncated), (0, true));
        assert!(!all_touched().iter().any(|it| it.ends_with(END)));
    }
}

/// SL-8. Whoever wants Goober to read more in the home folder has to say so where
/// people look for it.
#[test]
fn the_documents_name_every_place() {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let security = include_str!("../../../docs/SECURITY.md");
    let (_, section) = security.split_once("\n## Skills\n").expect("is there");
    let section = words(section.split("\n## ").next().unwrap_or_default());
    let page = words(include_str!("../../../docs/SKILLS.md"));
    for shelf in &PLACES {
        let named = format!("`{}`", shelf.folder);
        assert!(section.contains(&named), "SECURITY.md: {named}");
        assert!(page.contains(&named), "SKILLS.md: {named}");
    }
    for promise in [
        "**What is read in your home folder (I6).**",
        "Nothing else below those folders is opened or listed",
        "Nothing is written there, ever.",
        "**Nothing in it is done (I3).**",
    ] {
        assert!(section.contains(promise), "{promise}");
    }
    let most = format!("at most {} KiB", SKILL_BYTES / 1024);
    assert!(section.contains(&most), "{most}");
    let most = format!("Goober looks at {SKILLS} at most");
    assert!(page.contains(&most), "{most}");
    let protocol = include_str!("../../../docs/PROTOCOL.md");
    for method in ["`skill.list`", "`message.skill`"] {
        assert!(protocol.contains(method), "PROTOCOL.md: {method}");
    }
}

#[test]
fn what_is_not_offered_is_not_there() {
    let (_dir, real) = temp_dir();
    let skills = real.join(".claude/skills");
    let only_theirs = "---\nuser-invocable: false\n---\nx";
    write(&skills.join("theirs/SKILL.md"), only_theirs);
    write(&skills.join("two words/SKILL.md"), "x");
    write(&skills.join("empty/other.md"), "x");
    write(
        &skills.join("hint/SKILL.md"),
        "---\nargument-hint: \"[file]\"\n---\nx",
    );
    let shelves = Shelves::of_user(&real);
    let found = list(&shelves);
    assert_eq!(names(&found), [("hint", Place::ClaudeSkills)]);
    assert_eq!(found.skills[0].about.hint.as_deref(), Some("[file]"));
    assert_eq!(found.left_out, 1);
    let theirs = read(&shelves, Place::ClaudeSkills, "theirs");
    assert_eq!(theirs, Err(NoSkill::NotFound));
    // Nobody has to have any of it.
    let (_dir, bare) = temp_dir();
    assert_eq!(list(&Shelves::of_user(&bare)), Skills::default());
    let nowhere = Shelves::of_user(&bare.join("gone"));
    assert_eq!(list(&nowhere), Skills::default());
}
