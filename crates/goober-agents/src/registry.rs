//! The coding tools that Goober can run, by the name that a run stores.
//!
//! Nothing outside an adapter names a tool: the engine finds the adapter of a
//! run here, by the run's `tool`.

use crate::{Claude, Codex, CodingAgentAdapter};

/// One line for each.
pub static ALL: [&dyn CodingAgentAdapter; 2] = [&Claude, &Codex];

/// None for a tool that Goober does not run.
pub fn named(name: &str) -> Option<&'static dyn CodingAgentAdapter> {
    ALL.iter().copied().find(|it| it.name() == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_has_its_own_name_and_setting() {
        for adapter in ALL {
            assert!(named(adapter.name()).is_some_and(|it| it.name() == adapter.name()));
            assert_eq!(
                adapter.path_setting(),
                format!("tools.{}.path", adapter.name())
            );
        }
        for unknown in ["", "opencode", "pi", "Claude", "codex "] {
            assert!(named(unknown).is_none(), "{unknown:?}");
        }
    }
}
