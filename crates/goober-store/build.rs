//! Compiles every file in `migrations/` into the crate, in order, so adding a
//! migration means adding one file and changing no code.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"))
        .join("migrations");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("migrations/ is readable")
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    files.sort();

    let mut list = String::from("&[\n");
    for (index, file) in files.iter().enumerate() {
        let name = file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("UTF-8");
        let number: usize = name
            .split_once('_')
            .and_then(|(number, _)| number.parse().ok())
            .unwrap_or_else(|| panic!("{name}: expected NNNN_name.sql"));
        assert_eq!(
            number,
            index + 1,
            "{name}: migrations are numbered 1, 2, 3 without gaps"
        );
        println!("cargo::rerun-if-changed={}", file.display());
        writeln!(
            list,
            "Migration {{ version: {number}, name: {name:?}, sql: include_str!({:?}) }},",
            file.display().to_string()
        )
        .expect("writing to a string");
    }
    list.push(']');
    let out = std::env::var("OUT_DIR").expect("set by cargo");
    std::fs::write(Path::new(&out).join("migrations.rs"), list).expect("OUT_DIR is writable");
}
