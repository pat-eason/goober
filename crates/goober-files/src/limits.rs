//! How much there can be of anything.

/// The largest file whose text is read, in bytes.
pub const FILE_BYTES: u64 = 2 * 1024 * 1024;

/// The largest file that is compared with what it was, in bytes.
pub const COMPARED_BYTES: u64 = 16 * 1024 * 1024;

/// Zero bytes are looked for in this much of the start of a file. Text has none.
pub const BINARY_LOOK: usize = 8 * 1024;

/// Lines of a file that are given back.
pub const LINES: usize = 50_000;

/// A line with more characters than this is pointed out.
pub const LONG_LINE: usize = 5_000;

/// Entries of a directory that are given back.
pub const ENTRIES: usize = 5_000;

/// Names of a directory that are looked at. Whatever comes after these is left
/// out without having been compared with them.
pub const NAMES: usize = 1_000_000;

/// The longest path inside of a folder, in bytes. macOS takes no longer one.
pub const PATH_BYTES: usize = 1023;

/// Files that one search opens.
pub const SEARCHED_FILES: usize = 100_000;

/// Bytes that one search reads.
pub const SEARCHED_BYTES: u64 = 512 * 1024 * 1024;

/// The longest text that is looked for, in characters.
pub const QUERY: usize = 200;

/// Directories that are remembered as changed until somebody asks. With more,
/// the answer is to look at everything again.
pub const CHANGED: usize = 1_000;

/// The longest skill that is used, in bytes.
pub const SKILL_BYTES: u64 = 64 * 1024;

/// The longest text that one can become with what the user wrote in it, in bytes.
pub const SKILL_FILLED: usize = 256 * 1024;

/// Files that one list of skills opens.
pub const SKILLS: usize = 300;

/// This much of the start of a skill is read for a list, in bytes.
pub const SKILL_HEAD: usize = 16 * 1024;

/// The longest name that a skill or a folder of commands can have, in characters.
pub const SKILL_NAME: usize = 64;

/// How many parts the name of a command can have: its folders and itself.
pub const SKILL_DEPTH: usize = 4;

/// Folders that one list of skills looks into, for a project or for the user.
pub const SKILL_FOLDERS: usize = 100;
