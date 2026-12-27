//! The spending limits and the prices the user entered.

use std::sync::LazyLock;

use goober_chat::call::Refusal;
use goober_chat::money::{MicroUsd, Rate};
use goober_chat::prices::{Prices, Rates};
use goober_chat::provider::ProviderId;
use goober_chat::spend::{Limit, Limits, Pays, PlanLimits};
use goober_protocol::chat::{
    ChatLimits, ModelName, ModelPrice, ModelRates, PlanLimit, PlanLimits as WirePlanLimits,
    SetLimits, SetPlanLimits, SetPrice, SpendLimit, SpendLimits,
};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use rusqlite::types::ValueRef;

use super::{Chat, ChatError};
use crate::services::workspace::Rows;

// Also in the list of all settings, which says that only this file uses them.
pub(crate) const BURST_ASK: &str = "limits.burst_ask";
pub(crate) const DAILY_STOP: &str = "limits.daily_stop";
// The same two for what a plan pays for, in requests.
pub(crate) const PLAN_BURST: &str = "limits.plan.burst_requests";
pub(crate) const PLAN_DAILY: &str = "limits.plan.daily_requests";
const OFF: &str = "off";

impl Chat {
    pub async fn limits(&self) -> Result<SpendLimits, ChatError> {
        self.read(|r| Ok(to_wire(&limits(r)?))).await
    }

    /// Takes effect on the next request. One that is on its way is not touched.
    pub async fn set_limits(
        &self,
        actor: Actor,
        params: SetLimits,
    ) -> Result<SpendLimits, ChatError> {
        for limit in [params.burst_ask, params.daily_stop].into_iter().flatten() {
            if matches!(limit, SpendLimit::MicroUsd(amount) if amount > ChatLimits::MICRO_USD) {
                return Err(ChatError::refused(
                    "amount_too_large",
                    "the limit: at most a million dollars; turn it off for no limit",
                ));
            }
        }
        let done = self
            .write(move |tx| {
                let now = limits(tx)?;
                for (key, now, new) in [
                    (BURST_ASK, now.burst_ask, params.burst_ask),
                    (DAILY_STOP, now.daily_stop, params.daily_stop),
                ] {
                    let new = new.map(from_wire);
                    if let Some(new) = new.filter(|new| *new != now) {
                        let [now, new] = [now, new].map(|it| it.map(MicroUsd::get));
                        set_limit(tx, actor, key, now, new)?;
                    }
                }
                Ok(to_wire(&limits(tx)?))
            })
            .await?;
        Ok(done.value)
    }

    pub async fn plan_limits(&self) -> Result<WirePlanLimits, ChatError> {
        self.read(|r| Ok(plan_to_wire(&limits(r)?.plan))).await
    }

    /// Takes effect on the next request, like those in dollars.
    pub async fn set_plan_limits(
        &self,
        actor: Actor,
        params: SetPlanLimits,
    ) -> Result<WirePlanLimits, ChatError> {
        for limit in [params.burst_ask, params.daily_stop].into_iter().flatten() {
            if matches!(limit, PlanLimit::Requests(most) if most > ChatLimits::PLAN_REQUESTS) {
                return Err(ChatError::refused(
                    "number_too_large",
                    format!(
                        "the limit: at most {} requests; turn it off for no limit",
                        ChatLimits::PLAN_REQUESTS
                    ),
                ));
            }
        }
        let done = self
            .write(move |tx| {
                let now = limits(tx)?.plan;
                for (key, now, new) in [
                    (PLAN_BURST, now.burst_ask, params.burst_ask),
                    (PLAN_DAILY, now.daily_stop, params.daily_stop),
                ] {
                    let new = new.map(|new| match new {
                        PlanLimit::Off => Limit::Off,
                        PlanLimit::Requests(most) => Limit::Amount(most),
                    });
                    if let Some(new) = new.filter(|new| *new != now) {
                        set_limit(tx, actor, key, now, new)?;
                    }
                }
                Ok(plan_to_wire(&limits(tx)?.plan))
            })
            .await?;
        Ok(done.value)
    }

    /// What is known about a model, if anything.
    pub async fn price(&self, params: ModelName) -> Result<ModelPrice, ChatError> {
        let provider = provider(&params.provider)?;
        model(&params.model)?;
        self.read(move |r| Ok(describe(r, provider, params.model)?))
            .await
    }

    /// Goes before the price that Goober came with, from the next request on.
    pub async fn set_price(&self, actor: Actor, params: SetPrice) -> Result<ModelPrice, ChatError> {
        let provider = provider(&params.provider)?;
        if provider.pays() == Pays::Plan {
            return Err(ChatError::refused(
                "paid_by_plan",
                "a monthly plan pays for this one, so it has no price",
            ));
        }
        let token = model(&params.model)?;
        let rate = |rate: u64| {
            if rate > ChatLimits::RATE {
                return Err(ChatError::refused(
                    "amount_too_large",
                    "the price: at most a million dollars for a million tokens",
                ));
            }
            Ok(to_rate(rate))
        };
        let rates = Rates::entered(
            provider,
            rate(params.input)?,
            rate(params.output)?,
            params.cache_read.map(rate).transpose()?,
            params.cache_write.map(rate).transpose()?,
        );
        let done = self
            .write(move |tx| {
                if entered(tx, provider, &params.model)? != Some(rates) {
                    let row = RowChange::upsert(
                        "model_price",
                        [
                            ("provider", provider.as_str().into()),
                            ("model", token.clone()),
                        ],
                        [
                            ("input", micro(rates.input)),
                            ("cache_read", micro(rates.cache_read)),
                            ("cache_write", micro(rates.cache_write)),
                            ("output", micro(rates.output)),
                            ("updated_seq", Value::SEQ),
                        ],
                    );
                    tx.append(
                        NewEvent::new(actor, "price.set", "model_price", "model_price")
                            .data("provider", provider.as_str())
                            .data("model", token)
                            .row(row),
                    )?;
                }
                Ok(describe(tx, provider, params.model)?)
            })
            .await?;
        Ok(done.value)
    }
}

/// The limits as they are now. There is no default: what the user never chose
/// is [`Limit::Unset`].
pub(super) fn limits(db: &impl Rows) -> Result<Limits, StoreError> {
    let mut limits = Limits {
        burst_ask: Limit::Unset,
        daily_stop: Limit::Unset,
        plan: PlanLimits::UNSET,
    };
    let found = db.rows(
        "SELECT key, value FROM setting WHERE key IN (?1, ?2, ?3, ?4)",
        [BURST_ASK, DAILY_STOP, PLAN_BURST, PLAN_DAILY],
        |row| {
            let limit = match row.get_ref(1)? {
                ValueRef::Integer(amount) => Limit::Amount(amount.unsigned_abs()),
                ValueRef::Text(name) if name == OFF.as_bytes() => Limit::Off,
                // Nothing writes this. Asking the user again is the safe way.
                _ => Limit::Unset,
            };
            Ok((row.get::<_, String>(0)?, limit))
        },
    )?;
    for (key, limit) in found {
        match key.as_str() {
            BURST_ASK => limits.burst_ask = limit.map(MicroUsd::new),
            DAILY_STOP => limits.daily_stop = limit.map(MicroUsd::new),
            PLAN_BURST => limits.plan.burst_ask = limit,
            _ => limits.plan.daily_stop = limit,
        }
    }
    Ok(limits)
}

/// The limit of the day for plans, in requests. None without one.
pub(in crate::services) fn plan_day_limit(db: &impl Rows) -> Result<Option<u64>, StoreError> {
    Ok(match limits(db)?.plan.daily_stop {
        Limit::Amount(most) => Some(most),
        Limit::Off | Limit::Unset => None,
    })
}

/// The limit of the day in millionths of a dollar. None without one.
pub(in crate::services) fn day_limit(db: &impl Rows) -> Result<Option<u64>, StoreError> {
    Ok(match limits(db)?.daily_stop {
        Limit::Amount(amount) => Some(amount.get()),
        Limit::Off | Limit::Unset => None,
    })
}

/// Names the limit of the day without telling it: the number of the event with
/// which the user chose it.
pub(in crate::services) fn day_limit_since(db: &impl Rows) -> Result<Option<i64>, StoreError> {
    let since = "SELECT updated_seq FROM setting WHERE key = ?1";
    db.one(since, [DAILY_STOP], |row| row.get(0))
}

/// An error unless the user has chosen both limits for what is paid like this,
/// "off" being a choice. Those for the other kind do not matter to it.
pub(super) fn check_chosen(db: &impl Rows, pays: Pays) -> Result<(), ChatError> {
    match limits(db)?.unset(pays) {
        true => Err(not_chosen(pays)),
        false => Ok(()),
    }
}

pub(super) fn not_chosen(pays: Pays) -> ChatError {
    let message = match pays {
        Pays::Money => "choose both spending limits first; either can be off",
        Pays::Plan => "choose both limits for your plans first; either can be off",
    };
    ChatError::refused(Refusal::not_set(pays).code(), message)
}

fn set_limit(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    key: &'static str,
    old: Limit<u64>,
    new: Limit<u64>,
) -> Result<(), StoreError> {
    let value = |limit| match limit {
        Limit::Unset => Value::NULL,
        Limit::Off => OFF.into(),
        Limit::Amount(amount) => i64::try_from(amount).unwrap_or(i64::MAX).into(),
    };
    let change = RowChange::insert(
        "setting_change",
        [("id", (&Id::new()).into())],
        [
            ("key", key.into()),
            ("old_value", value(old)),
            ("new_value", value(new)),
            ("actor", actor.as_str().into()),
            ("seq", Value::SEQ),
        ],
    );
    let setting = RowChange::upsert(
        "setting",
        [("key", key.into())],
        [("value", value(new)), ("updated_seq", Value::SEQ)],
    );
    tx.append(
        NewEvent::new(actor, "setting.changed", "setting", key)
            .row(setting)
            .row(change),
    )?;
    Ok(())
}

fn from_wire(limit: SpendLimit) -> Limit {
    match limit {
        SpendLimit::Off => Limit::Off,
        SpendLimit::MicroUsd(amount) => Limit::Amount(MicroUsd::new(amount)),
    }
}

fn to_wire(limits: &Limits) -> SpendLimits {
    let wire = |limit: Limit| match limit {
        Limit::Unset => None,
        Limit::Off => Some(SpendLimit::Off),
        Limit::Amount(amount) => Some(SpendLimit::MicroUsd(amount.get())),
    };
    SpendLimits {
        burst_ask: wire(limits.burst_ask),
        daily_stop: wire(limits.daily_stop),
    }
}

fn plan_to_wire(limits: &PlanLimits) -> WirePlanLimits {
    let wire = |limit| match limit {
        Limit::Unset => None,
        Limit::Off => Some(PlanLimit::Off),
        Limit::Amount(most) => Some(PlanLimit::Requests(most)),
    };
    WirePlanLimits {
        burst_ask: wire(limits.burst_ask),
        daily_stop: wire(limits.daily_stop),
    }
}

/// The price list as a request to this model needs it.
pub(in crate::services) fn prices(
    db: &impl Rows,
    provider: ProviderId,
    model: &str,
) -> Result<Prices, StoreError> {
    // Read once: it is a text with a few dozen models.
    static BUILT_IN: LazyLock<Prices> = LazyLock::new(Prices::built_in);
    let mut prices = BUILT_IN.clone();
    if let Some(rates) = entered(db, provider, model)? {
        prices.set(provider, model, rates);
    }
    Ok(prices)
}

fn entered(db: &impl Rows, provider: ProviderId, model: &str) -> Result<Option<Rates>, StoreError> {
    db.one(
        "SELECT input, cache_read, cache_write, output FROM model_price
         WHERE provider = ?1 AND model = ?2",
        [provider.as_str(), model],
        |row| {
            let rate = |column| {
                let micro = row.get::<_, i64>(column)?;
                Ok::<_, rusqlite::Error>(to_rate(micro.unsigned_abs()))
            };
            Ok(Rates {
                input: rate(0)?,
                cache_read: rate(1)?,
                cache_write: rate(2)?,
                output: rate(3)?,
            })
        },
    )
}

fn describe(db: &impl Rows, provider: ProviderId, model: String) -> Result<ModelPrice, StoreError> {
    let entered = entered(db, provider, &model)?;
    let known = prices(db, provider, &model)?.model(provider, &model);
    Ok(ModelPrice {
        provider: provider.as_str().to_owned(),
        model,
        rates: known.price.map(|price| ModelRates {
            input: price.rates.input.micro_usd_per_million(),
            cache_read: price.rates.cache_read.micro_usd_per_million(),
            cache_write: price.rates.cache_write.micro_usd_per_million(),
            output: price.rates.output.micro_usd_per_million(),
        }),
        entered: entered.is_some(),
        context: known.context,
    })
}

fn micro(rate: Rate) -> Value {
    let micro = rate.micro_usd_per_million();
    i64::try_from(micro).unwrap_or(i64::MAX).into()
}

/// A rate is made from the decimal number on a price page.
fn to_rate(micro: u64) -> Rate {
    let dollars = format!("{}.{:06}", micro / 1_000_000, micro % 1_000_000);
    // Six decimals and a whole number that came out of a u64 always fit.
    Rate::parse(&dollars).unwrap_or_else(|_| unreachable!("a plain decimal number"))
}

pub(super) fn provider(name: &str) -> Result<ProviderId, ChatError> {
    ProviderId::from_name(name).ok_or_else(|| {
        let known = ProviderId::ALL.map(ProviderId::as_str).join(", ");
        ChatError::refused("provider_unknown", format!("provider: one of {known}"))
    })
}

/// The id of a model goes into the event log, where it stays. So a key that was
/// pasted into the wrong field must not pass for one. The same rule holds for
/// the model of an agent.
pub(super) fn model(text: &str) -> Result<Value, ChatError> {
    let start = text.get(..3).unwrap_or_default().to_ascii_lowercase();
    let is_key = ["sk-", "fw_", "fw-"].contains(&start.as_str());
    let allowed = |it: u8| it.is_ascii_alphanumeric() || b"._:/@-".contains(&it);
    let token = Value::token(text).ok();
    let token = token.filter(|_| !is_key && text.bytes().all(allowed));
    token.ok_or_else(|| {
        ChatError::refused(
            "model_invalid",
            "model: the provider's id of a model, and not an API key",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_keeps_every_millionth() {
        for micro in [0, 1, 375_000, 1_000_000, 10_000_001, ChatLimits::RATE] {
            assert_eq!(to_rate(micro).micro_usd_per_million(), micro);
        }
    }

    #[test]
    fn a_key_is_no_model() {
        for good in ["claude-opus-5", "accounts/fireworks/models/x", "gpt-5.5"] {
            assert!(model(good).is_ok(), "{good}");
        }
        for bad in ["", "sk-ant-123", "SK-123", "fw_123", "two words", "a+b"] {
            assert!(model(bad).is_err(), "{bad}");
        }
    }
}
