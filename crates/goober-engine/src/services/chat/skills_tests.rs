//! In a file of its own, because it names a few of the places. Only `goober-files`
//! may do that otherwise, see `scripts/check-forbidden-strings.sh`.

use std::sync::mpsc;
use std::{fs, thread};

use super::*;

/// SL-7. As many lists as can wait for the drive get no answer from it, and the
/// engine goes on: with one thread for everything, that is only so if none of
/// them has it.
#[tokio::test(flavor = "current_thread")]
async fn a_slow_drive_keeps_nothing_else_waiting() {
    let reading = Arc::new(Reading {
        longest: Duration::MAX,
        ..Reading::default()
    });
    let (answers, drives): (Vec<_>, Vec<_>) = (0..AT_ONCE).map(|_| mpsc::channel::<()>()).unzip();
    let here = thread::current().id();
    let waiting: Vec<_> = drives
        .into_iter()
        .map(|drive| {
            let reading = Arc::clone(&reading);
            let job = move || {
                assert_ne!(thread::current().id(), here, "it has the engine's thread");
                drive.recv()
            };
            tokio::spawn(async move { reading.on_drive(job).await })
        })
        .collect();
    // Each of them has begun once no place is left.
    while reading.places.available_permits() > 0 {
        let ended = waiting.iter().any(|it| it.is_finished());
        assert!(!ended, "one ended before the drive answered");
        tokio::task::yield_now().await;
    }
    let other = tokio::spawn(async { "went on" });
    assert_eq!(other.await.expect("it runs"), "went on");
    assert!(waiting.iter().all(|it| !it.is_finished()));
    for drive in answers {
        drive.send(()).expect("somebody waits for it");
    }
    for list in waiting {
        list.await
            .expect("it runs")
            .expect("it is done")
            .expect("it was told");
    }
    assert_eq!(reading.places.available_permits(), AT_ONCE);
}

#[tokio::test]
async fn a_drive_that_says_nothing_is_given_up() {
    let reading = Reading {
        longest: Duration::ZERO,
        ..Reading::default()
    };
    let places = Arc::clone(&reading.places);
    let taken = places.acquire_many_owned(AT_ONCE as u32).await;
    let done = reading.on_drive(|| ()).await;
    assert_eq!(
        done.expect_err("there is no place").code(),
        "skills_timeout"
    );
    drop(taken);
}

/// SL-7. Those of the project come first, and a project with more of them than a
/// list has leaves room for the user's own.
#[test]
fn a_list_has_those_of_every_folder_and_the_users_own() {
    let dir = tempfile::tempdir().expect("a folder");
    let real = dir.path().canonicalize().expect("exists");
    let write = |folder: &str, name: &str| {
        let place = real.join(folder).join(".agents/skills").join(name);
        fs::create_dir_all(&place).expect("creates");
        fs::write(place.join("SKILL.md"), "Look at the soil.").expect("writes");
    };
    for number in 0..limits::SKILLS {
        write("many", &format!("m{number:03}"));
    }
    write("few", "water");
    write("home", "plan");
    let folder = |id: &str| Folder {
        id: id.to_owned(),
        name: StoredText::Text(format!("the {id}")),
        path: real.join(id).display().to_string(),
    };
    let home = real.join("home");
    let of = |it: &SkillEntry| (it.skill.folder_id.clone(), it.folder.clone());

    // One that is gone has none, and says nothing.
    let found = list(vec![folder("few"), folder("gone")], &home);
    assert!(!found.truncated);
    let few = StoredText::Text("the few".to_owned());
    let whose: Vec<_> = found.skills.iter().map(of).collect();
    assert_eq!(whose, [(Some("few".to_owned()), Some(few)), (None, None)]);

    let found = list(vec![folder("many")], &home);
    assert!(found.truncated);
    assert_eq!(found.skills.len(), OF_PROJECT + 1);
    assert_eq!(
        of(&found.skills[0]),
        (Some("many".to_owned()), None),
        "one folder needs no name"
    );
    assert_eq!(found.skills[OF_PROJECT].skill.name, "plan");
}

/// Some letters take up room and show nothing. With one of them a project could have
/// a skill that looks like one of the user's.
#[test]
fn a_name_shows_all_of_its_characters() {
    let dir = tempfile::tempdir().expect("a folder");
    let real = dir.path().canonicalize().expect("exists");
    let top = real.display().to_string();
    let letters = ('\0'..=char::MAX).filter(|it| it.is_alphanumeric());
    let unseen: Vec<_> = letters
        .filter(|it| goober_text::has_hidden(&it.to_string()))
        .collect();
    assert_eq!(unseen.len(), 4, "{unseen:x?}");
    let read_it = |name: String| {
        let place = real.join(".claude/skills").join(&name);
        fs::create_dir_all(&place).expect("creates");
        fs::write(place.join("SKILL.md"), "Look at the soil.").expect("writes");
        let text = format!("/{name}");
        let chosen = SkillRef {
            name,
            place: SkillPlace::ClaudeSkills,
            folder_id: Some("here".to_owned()),
        };
        read(chosen, Some(&top), &text).map(|it| it.kept.text)
    };
    for letter in &unseen {
        for name in [format!("plan{letter}"), format!("{letter}plan")] {
            assert_eq!(read_it(name).err(), Some(NoSkill::NotFound));
        }
    }
    let plain = ["gie\u{df}en", "plan"];
    for name in plain {
        assert_eq!(read_it(name.to_owned()).as_deref(), Ok("Look at the soil."));
    }
    let here = Folder {
        id: "here".to_owned(),
        name: StoredText::Text("here".to_owned()),
        path: top.clone(),
    };
    // As a project and as a home folder.
    for found in [
        list(vec![here], &real.join("nobody")),
        list(Vec::new(), &real),
    ] {
        let there: Vec<_> = found.skills.iter().map(|it| &it.skill.name).collect();
        assert_eq!(there, plain);
        assert_eq!(found.left_out as usize, 2 * unseen.len());
    }
}

#[test]
fn a_skill_is_what_the_text_begins_with() {
    let all = [
        ("/plan", Some("")),
        (" \n/plan the garden", Some(" the garden")),
        ("/plan\nthe garden", Some("\nthe garden")),
        ("/planning", None),
        ("/plan:b", None),
        ("plan", None),
        ("do /plan", None),
        ("//plan", None),
    ];
    for (text, expected) in all {
        assert_eq!(arguments(text, "plan"), expected, "{text}");
    }
}
