//! The sites that a link in an agent's message opens without a question.
//!
//! The address of a link can carry what an agent has read to whoever owns the
//! site. So only the user adds one, with a click of their own, and it stands
//! for exactly that host.
//! What runs on this Mac is never one of them: opening an address there can make a
//! program do something, so that asks each time.
//!
//! One site at a time, and not the whole list: two windows that each add one
//! must not undo each other's.

use goober_protocol::settings::{AllowedSite, SettingsChanged};
use goober_protocol::workspace::Versioned;
use goober_store::{Actor, WriteTx};
use serde_json::json;

use super::{ALLOWED_SITES, Settings, SettingsError, changed, current, known, set_own, versioned};
use crate::settings_registry::{is_host, is_this_mac};

impl Settings {
    pub async fn allow_site(
        &self,
        actor: Actor,
        params: AllowedSite,
    ) -> Result<Versioned<SettingsChanged>, SettingsError> {
        let AllowedSite { host } = params;
        if !is_host(&host) || is_this_mac(&host) {
            return Err(SettingsError::refused(
                "host_invalid",
                "host: the name of one host in small letters, without a port or a path, and not this Mac",
            ));
        }
        let done = self.write(move |tx| {
            change(tx, actor, |hosts| {
                if !hosts.contains(&host) {
                    hosts.push(host);
                }
            })
        });
        Ok(done.await?.value)
    }

    /// Removing one that is not there is fine.
    pub async fn remove_site(
        &self,
        actor: Actor,
        params: AllowedSite,
    ) -> Result<Versioned<SettingsChanged>, SettingsError> {
        let done =
            self.write(move |tx| change(tx, actor, |hosts| hosts.retain(|it| *it != params.host)));
        Ok(done.await?.value)
    }
}

fn change(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    edit: impl FnOnce(&mut Vec<String>),
) -> Result<Versioned<SettingsChanged>, SettingsError> {
    let now = current(tx, ALLOWED_SITES)?;
    let mut hosts: Vec<String> = serde_json::from_value(now).unwrap_or_default();
    // From before this was a rule.
    hosts.retain(|host| !is_this_mac(host));
    edit(&mut hosts);
    set_own(tx, actor, ALLOWED_SITES, &json!(hosts))?;
    let changed = changed(tx, [known(ALLOWED_SITES)?], None)?;
    versioned(tx, changed)
}
