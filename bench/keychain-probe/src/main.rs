//! Uses one entry in the login Keychain, so that a person can see whether
//! macOS asks first. Run by `scripts/probe-keychain.sh`, which starts each
//! step as a new process, as a restarted engine would be.

use std::process::ExitCode;

use security_framework::passwords::{
    PasswordOptions, delete_generic_password, generic_password, set_generic_password,
};

/// For this probe only. The product uses another name.
const SERVICE: &str = "app.goober.bench";
const ACCOUNT: &str = "keychain-probe";
/// Not a secret.
const VALUE: &[u8] = b"written by the Goober keychain probe";

/// Set while compiling, so that two builds are two different programs.
const BUILD: &str = match option_env!("PROBE_BUILD") {
    Some(build) => build,
    None => "dev",
};

fn main() -> ExitCode {
    let step = std::env::args().nth(1).unwrap_or_default();
    let result = match step.as_str() {
        "write" => set_generic_password(SERVICE, ACCOUNT, VALUE).map_err(|err| err.to_string()),
        "read" => match generic_password(PasswordOptions::new_generic_password(SERVICE, ACCOUNT)) {
            Ok(value) if value == VALUE => Ok(()),
            Ok(_) => Err("the entry holds something else".to_owned()),
            Err(err) => Err(err.to_string()),
        },
        "delete" => delete_generic_password(SERVICE, ACCOUNT).map_err(|err| err.to_string()),
        // Touches nothing.
        "about" => {
            println!("build {BUILD}, service {SERVICE}");
            return ExitCode::SUCCESS;
        }
        _ => Err("use write, read, delete or about".to_owned()),
    };
    match result {
        Ok(()) => {
            println!("build {BUILD}: {step} ok");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("build {BUILD}: {step} failed: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    /// The names the product uses start with one of these (see the plan for
    /// `goober-secrets`). The probe must never meet a real entry.
    #[test]
    fn the_service_is_not_a_production_one() {
        assert_eq!(super::SERVICE, "app.goober.bench");
        for production in [goober_secrets::RELEASE_SERVICE, "app.goober.dev"] {
            assert!(!super::SERVICE.starts_with(production));
        }
    }
}
