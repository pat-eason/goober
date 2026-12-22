//! What the user is told before a workspace goes when filters manage some of its
//! files, as Git LFS does.

mod common;
mod delivery;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;

use projws::removal::{group, kinds};
use projws::{Scene, commit, git, path, repository, snapshot, write};
use serde_json::json;

/// No computer has settings for a filter of this name.
const OWN: &str = "goober-tests-own";

const FILES: [&str; 3] = ["one.bin", "sub/three.bin", "two.bin"];

/// Small letters in the folder, and capital ones in the repository. Both have
/// the same length, so git has to read a file to know.
const FILTER: [(&str, &str); 3] = [
    ("clean", "tr a-z A-Z"),
    ("smudge", "tr A-Z a-z"),
    ("required", "true"),
];

/// A repository whose own settings, or those of the user, name the filter.
fn managed(scene: &mut Scene, name: &str, users: bool) -> (std::path::PathBuf, String) {
    let main = repository(&scene.real.join(name));
    let key = |part: &str| format!("filter.{OWN}.{part}");
    for (part, value) in FILTER {
        git(&main, &["config", &key(part), value]);
    }
    write(
        &main.join(".gitattributes"),
        &format!("*.bin filter={OWN}\n"),
    );
    for file in FILES {
        write(&main.join(file), "a picture\n");
    }
    commit(&main, "pictures");
    if users {
        git(
            &main,
            &["config", "--remove-section", &format!("filter.{OWN}")],
        );
        let lines = FILTER.map(|(part, value)| format!("\t{part} = {value}\n"));
        let text = format!("[filter \"{OWN}\"]\n{}", lines.concat());
        fs::write(scene.home.path().join(".gitconfig"), text).expect("write");
    }
    let id = scene.add(&main);
    (main, id)
}

/// Write the same into them again, as a program may that opens and saves them.
fn save_again(tree: &Path) {
    for file in FILES {
        let text = fs::read(tree.join(file)).expect("reads");
        assert_eq!(text, b"a picture\n", "the filter has made it");
        let now = tree.join(format!("{file}.new"));
        fs::write(&now, text).expect("write");
        fs::rename(now, tree.join(file)).expect("rename");
    }
}

#[test]
fn report_says_that_filters_are_off() {
    for users in [false, true] {
        let mut scene = Scene::new();
        let (main, repository) = managed(&mut scene, "shop", users);
        let one = scene.project(&repository, "one", json!({}));
        let tree = path(&one);
        save_again(&tree);
        let index = main.join(".git/worktrees/one/index");
        let before = (snapshot(&tree), fs::read(&index).expect("reads"));
        let report = scene.report(&one);
        assert_eq!(report["filters_off"], true, "of the user: {users}");
        // Nothing was done to them, and they are in the list all the same.
        assert_eq!(kinds(&report), ["changed"], "{report}");
        assert_eq!(group(&report, "changed").expect("a group"), FILES);
        let after = (snapshot(&tree), fs::read(&index).expect("reads"));
        assert!(before == after, "looking changes nothing");
        if !users {
            assert_eq!(git(&tree, &["status", "--porcelain"]), "");
        }
        // It is a yes for these lists, and they are the same.
        let answer = scene.agree(&one, &report["seen"]);
        assert_eq!(answer["outcome"], "trashed");
    }
}

/// A filter can have any name. With some of them it cannot be turned off, and
/// then nobody looks at the files. The report says that already.
#[test]
fn filters_with_odd_names() {
    let mut scene = Scene::new();
    let (main, repository) = scene.repository("shop");
    let one = scene.project(&repository, "one", json!({}));
    let config = main.join(".git/config");
    let plain = fs::read(&config).expect("reads");
    let mut report_with = |name: &[u8]| {
        let more = [b"[filter \"", name, b"\"]\n\tclean = exit 1\n"].concat();
        fs::write(&config, [&plain[..], &more].concat()).expect("write");
        scene.report(&one)
    };
    for name in ["a.b", "\u{e9} \u{202e}x", "-c", "UPPER", "a\\\"b", "%s$(x)"] {
        let report = report_with(name.as_bytes());
        assert_eq!(report["filters_off"], true, "{name}");
        assert_eq!(kinds(&report), [""; 0], "{name}: {report}");
    }
    for name in [&b"a=b"[..], b"a\xffb"] {
        let report = report_with(name);
        assert_eq!(report["filters_off"], false, "{report}");
        assert_eq!(report["groups"][0]["kind"], "changed", "{report}");
        assert_eq!(report["groups"][0]["checked"], false, "{report}");
    }
}
