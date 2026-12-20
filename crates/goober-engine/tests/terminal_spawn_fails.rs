//! What happens when a program cannot be started on a terminal. Alone in its file
//! because descriptors belong to the whole process.

mod common;

use common::wait_for;
use goober_engine::spawn::{Environment, Program};
use goober_pty::{GridMode, Pty, TermSize};

#[test]
fn what_cannot_start_on_a_terminal_is_an_error() {
    let open = || std::fs::read_dir("/dev/fd").expect("lists").count();
    let before = open();
    for path in ["/nonexistent", "/etc/hosts"] {
        let pty = Pty::open(TermSize::new(80, 24)).expect("a terminal");
        let failed = Program::new(path, Environment::new()).host(pty, GridMode::ScreenOnly);
        let code = failed.err().map(|err| err.code());
        assert_eq!(code, Some("spawn_failed"), "{path}");
    }
    wait_for("the descriptors to be closed", || {
        (open() <= before).then_some(())
    });
}
