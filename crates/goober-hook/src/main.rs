//! `goober-hook [--tool <name>] <event>`, with the input of a hook on its
//! standard input. Prints nothing and exits with 0, whatever happens. See the
//! library of this crate.

use std::panic;

fn main() {
    // A panic would print, and end with another code.
    panic::set_hook(Box::new(|_| {}));
    let _ = panic::catch_unwind(|| {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|it| it.into_string().unwrap_or_default())
            .collect();
        let (tool, event) = goober_hook::arguments(&args).unwrap_or_default();
        goober_hook::run(
            tool,
            event,
            std::io::stdin(),
            std::env::var_os(goober_hook::ENV_SOCKET),
            std::env::var(goober_hook::ENV_TOKEN).ok(),
        );
    });
    // Without waiting for a thread that still reads or sends.
    std::process::exit(0);
}
