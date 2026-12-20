//! `goober-hook <event>`, with the input of a hook on its standard input. Prints
//! nothing and exits with 0, whatever happens. See the library of this crate.

use std::panic;

fn main() {
    // A panic would print, and end with another code.
    panic::set_hook(Box::new(|_| {}));
    let _ = panic::catch_unwind(|| {
        let event = std::env::args_os().nth(1);
        let event = event.and_then(|it| it.into_string().ok());
        goober_hook::run(
            &event.unwrap_or_default(),
            std::io::stdin(),
            std::env::var_os(goober_hook::ENV_SOCKET),
            std::env::var(goober_hook::ENV_TOKEN).ok(),
        );
    });
    // Without waiting for a thread that still reads or sends.
    std::process::exit(0);
}
