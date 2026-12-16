//! Programs are started from an argument vector (security invariant I5), and in
//! one place, which is in the engine. This crate only looks after them.

use std::fs;
use std::path::Path;

#[test]
fn production_code_starts_no_program() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    for entry in fs::read_dir(src).expect("read src") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with("_tests.rs") || name == "testing.rs" {
            continue;
        }
        let text = fs::read_to_string(&path).expect("read source");
        for banned in ["sh -c", "\"-c\"", "Command", "posix_spawn", "exec"] {
            assert!(!text.contains(banned), "{name} contains {banned:?}");
        }
        checked += 1;
    }
    assert!(checked >= 8, "only {checked} files checked");
}
