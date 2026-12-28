//! What each model costs, and how much it can read.
//!
//! The built-in table is `prices.toml`. A price the user enters goes before it.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::money::{BadRate, MicroUsd, Rate, cost};
use crate::provider::{ProviderId, Usage};
use crate::tools::Support;

const TABLE: &str = include_str!("../prices.toml");

/// Anthropic charges a tenth more for a request that has to stay in the USA.
/// An account can make that its default, and only the reply tells.
const REGIONAL_PERCENT: u32 = 110;
const FULL_PERCENT: u32 = 100;

/// Prices per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rates {
    pub input: Rate,
    pub cache_read: Rate,
    pub cache_write: Rate,
    pub output: Rate,
}

impl Rates {
    /// From what a user enters. A cache price that is left out is filled in
    /// with the dearest one the provider has, as far as that is known, so that
    /// a guess never hides spending.
    pub fn entered(
        provider: ProviderId,
        input: Rate,
        output: Rate,
        cache_read: Option<Rate>,
        cache_write: Option<Rate>,
    ) -> Self {
        let write = match provider {
            ProviderId::Anthropic => input.times(2, 1),
            ProviderId::OpenAi => input.times(5, 4),
            // A plan has no prices, so nobody enters one.
            ProviderId::Fireworks | ProviderId::ClaudePlan | ProviderId::ChatGpt => input,
            // Any company can be behind it, so the dearest of them all.
            ProviderId::LiteLlm => input.times(2, 1),
        };
        Self {
            input,
            cache_read: cache_read.unwrap_or(input),
            cache_write: cache_write.unwrap_or(write),
            output,
        }
    }

    /// The same for a model of Anthropic's behind a proxy that was told up to where
    /// to cache. What [`entered`](Self::entered) filled in is for the case that
    /// nobody knows the company. Anthropic takes a quarter more than for the input
    /// for writing to the cache for five minutes, and at most a tenth for reading.
    /// What the user has entered stays.
    fn with_marks(self) -> Self {
        let filled_in = Self::entered(ProviderId::LiteLlm, self.input, self.output, None, None);
        if self != filled_in {
            return self;
        }
        Self {
            cache_read: self.input.times(1, 10),
            cache_write: self.input.times(5, 4),
            ..self
        }
    }

    fn dearest_input(&self) -> Rate {
        self.input.max(self.cache_read).max(self.cache_write)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Price {
    pub rates: Rates,
    /// The rates of a whole request whose prompt has more tokens than this.
    pub long: Option<(u64, Rates)>,
}

impl Price {
    /// See [`Rates::with_marks`].
    pub(crate) fn with_marks(self) -> Self {
        Self {
            rates: self.rates.with_marks(),
            long: self.long.map(|(over, rates)| (over, rates.with_marks())),
        }
    }

    /// What it costs at most to read a prompt that is in nobody's cache.
    pub fn reading(&self, provider: ProviderId, tokens: u64) -> MicroUsd {
        self.reserve(provider, tokens, 0)
    }

    /// Never less than what a request can cost: every input token at the
    /// dearest input rate, usually that of writing to the cache, and a reply of
    /// full length. `input_tokens` has to be an upper bound itself.
    pub(crate) fn reserve(
        &self,
        provider: ProviderId,
        input_tokens: u64,
        max_tokens: u32,
    ) -> MicroUsd {
        let price = |rates: &Rates| {
            let parts = [
                (input_tokens, rates.dearest_input()),
                (u64::from(max_tokens), rates.output),
            ];
            let percent = match provider {
                ProviderId::Anthropic => REGIONAL_PERCENT,
                // What somebody enters for a model of a proxy is all there is.
                ProviderId::OpenAi
                | ProviderId::Fireworks
                | ProviderId::LiteLlm
                | ProviderId::ClaudePlan
                | ProviderId::ChatGpt => FULL_PERCENT,
            };
            cost(&parts, percent)
        };
        let short = price(&self.rates);
        // The prompt may turn out shorter than the bound, so either can apply.
        match &self.long {
            Some((over, rates)) if input_tokens > *over => short.max(price(rates)),
            _ => short,
        }
    }

    /// What a reply cost. `output_tokens` is given apart from the usage so that
    /// the caller can fill in a bound where the provider did not say.
    pub(crate) fn of(&self, usage: &Usage, output_tokens: u64) -> Option<MicroUsd> {
        let prompt = usage.prompt_tokens()?;
        let rates = match &self.long {
            Some((over, rates)) if prompt > *over => rates,
            _ => &self.rates,
        };
        let parts = [
            (usage.input_tokens?, rates.input),
            (usage.cache_read_tokens?, rates.cache_read),
            (usage.cache_write_tokens?, rates.cache_write),
            (output_tokens, rates.output),
        ];
        let percent = if usage.regional {
            REGIONAL_PERCENT
        } else {
            FULL_PERCENT
        };
        Some(cost(&parts, percent))
    }
}

/// What is known about a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Model {
    pub price: Option<Price>,
    /// How many tokens a prompt can have.
    pub context: Option<u64>,
    /// Whether it can use tools the way that Goober talks to it.
    pub tools: Support,
}

/// The price list: the built-in one with the user's own on top.
#[derive(Debug, Clone)]
pub struct Prices {
    models: BTreeMap<(ProviderId, String), Model>,
}

impl Prices {
    /// The prices this build came with.
    pub fn built_in() -> Self {
        // A test reads the same text, so a build with a broken table cannot get
        // out. An empty list would only make every model unpriced.
        let table = table(TABLE).unwrap_or_default();
        let models = table.model.into_iter();
        let mut models: BTreeMap<_, _> = models
            .map(|row| ((row.provider, row.id.clone()), row.model()))
            .collect();
        for row in table.tools {
            for id in row.models {
                if let Some(model) = models.get_mut(&(row.provider, id)) {
                    model.tools = if row.can { Support::Yes } else { Support::No };
                }
            }
        }
        Self { models }
    }

    /// Uses the user's price for a model, whether it was listed or not.
    pub fn set(&mut self, provider: ProviderId, model: &str, rates: Rates) {
        self.models
            .entry((provider, model.to_owned()))
            .or_default()
            .price = Some(Price { rates, long: None });
    }

    /// A model that is not listed has no price and no known size.
    pub fn model(&self, provider: ProviderId, model: &str) -> Model {
        self.models
            .get(&(provider, model.to_owned()))
            .copied()
            .unwrap_or_default()
    }

    /// The models that come with a price, for a list to choose from.
    pub fn models(&self) -> impl Iterator<Item = (ProviderId, &str, &Model)> {
        self.models
            .iter()
            .map(|((provider, id), model)| (*provider, id.as_str(), model))
    }
}

/// A model of the built-in table, as people pick it from a list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listed {
    pub provider: ProviderId,
    pub id: String,
    /// What the provider calls it.
    pub name: String,
    /// The one to start with. Each provider has one.
    #[serde(default)]
    pub usual: bool,
    /// The day on which this was read, such as `2026-12-15`.
    pub as_of: String,
}

/// What this build knows of a provider, in the order of the table. None of it
/// was asked for: it is as old as `as_of` says.
pub fn listed(provider: ProviderId) -> impl Iterator<Item = &'static Listed> {
    static LISTED: LazyLock<Vec<Listed>> = LazyLock::new(|| {
        let table = table(TABLE).unwrap_or_default();
        let priced = table.model.into_iter().map(|row| Listed {
            provider: row.provider,
            id: row.id,
            name: row.name,
            usual: row.usual,
            as_of: row.as_of,
        });
        priced.chain(table.plan).collect()
    });
    LISTED.iter().filter(move |it| it.provider == provider)
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Table {
    #[allow(dead_code)]
    version: u32,
    model: Vec<Row>,
    /// Those that a plan answers with, which have no price.
    plan: Vec<Listed>,
    tools: Vec<ToolsRow>,
}

/// Which models of a provider can use tools, and which can't.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolsRow {
    provider: ProviderId,
    can: bool,
    models: Vec<String>,
    #[allow(dead_code)]
    as_of: String,
    #[allow(dead_code)]
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    provider: ProviderId,
    id: String,
    name: String,
    #[serde(default)]
    usual: bool,
    input: Rate,
    cache_read: Rate,
    cache_write: Option<Rate>,
    output: Rate,
    context: Option<u64>,
    long: Option<Long>,
    as_of: String,
    #[allow(dead_code)]
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Long {
    over: u64,
    input: Rate,
    cache_read: Rate,
    cache_write: Option<Rate>,
    output: Rate,
}

impl Row {
    fn model(&self) -> Model {
        Model {
            price: Some(Price {
                rates: Rates {
                    input: self.input,
                    cache_read: self.cache_read,
                    cache_write: self.cache_write.unwrap_or(self.input),
                    output: self.output,
                },
                long: self.long.as_ref().map(|long| {
                    (
                        long.over,
                        Rates {
                            input: long.input,
                            cache_read: long.cache_read,
                            cache_write: long.cache_write.unwrap_or(long.input),
                            output: long.output,
                        },
                    )
                }),
            }),
            context: self.context,
            tools: Support::Unknown,
        }
    }
}

/// Prices are written as text in the table, so that no decimal goes through a
/// floating-point number on its way in.
impl<'de> Deserialize<'de> for Rate {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(|BadRate| serde::de::Error::custom(BadRate))
    }
}

fn table(text: &str) -> Result<Table, toml::de::Error> {
    toml::from_str(text)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::spend::Pays;

    fn rate(dollars: &str) -> Rate {
        Rate::parse(dollars).expect("a price")
    }

    #[test]
    fn price_table_is_sound() {
        let rows = table(TABLE).expect("the table can be read").model;
        let mut seen = BTreeSet::new();
        for row in &rows {
            let id = &row.id;
            assert!(seen.insert((row.provider, id)), "{id} is listed twice");
            let official = match row.provider {
                ProviderId::Anthropic => "https://platform.claude.com/",
                ProviderId::OpenAi => "https://developers.openai.com/",
                ProviderId::Fireworks => "https://docs.fireworks.ai/",
                // What a proxy calls its models says nothing about a price.
                ProviderId::LiteLlm => panic!("{id} can have no price of ours"),
                ProviderId::ClaudePlan | ProviderId::ChatGpt => {
                    panic!("{id} is paid for by the month")
                }
            };
            assert!(row.source.starts_with(official), "{id}: {}", row.source);
            let date = row.as_of.as_bytes();
            assert!(
                date.len() == 10 && date[4] == b'-' && date[7] == b'-',
                "{id}: {}",
                row.as_of
            );
            let price = row.model().price.expect("listed models have a price");
            for rates in [Some(price.rates), price.long.map(|(_, rates)| rates)]
                .into_iter()
                .flatten()
            {
                assert!(rates.cache_read < rates.input, "{id}");
                assert!(rates.input <= rates.cache_write, "{id}");
                assert!(rates.cache_write < rates.output, "{id}");
                if row.provider == ProviderId::Anthropic {
                    // One hour in the cache costs twice the input price.
                    assert_eq!(rates.cache_write, rates.input.times(2, 1), "{id}");
                }
            }
            if let Some((over, long)) = price.long {
                assert!(price.rates.input < long.input, "{id}");
                assert!(row.context.expect("known") > over, "{id}");
            }
        }
        for provider in ProviderId::COMPANIES {
            assert!(rows.iter().any(|row| row.provider == provider));
        }
        assert_eq!(Prices::built_in().models().count(), rows.len());
    }

    /// Every model is in one list at most, and is one that is listed. For
    /// Anthropic and OpenAI each new model has to be put into one.
    #[test]
    fn what_is_said_about_tools_is_sound() {
        let table = table(TABLE).expect("the table can be read");
        let ids: BTreeSet<_> = table.model.iter().map(|it| (it.provider, &it.id)).collect();
        let mut seen = BTreeSet::new();
        for row in &table.tools {
            let official = match row.provider {
                ProviderId::Anthropic => "https://platform.claude.com/",
                ProviderId::OpenAi => "https://developers.openai.com/",
                ProviderId::Fireworks => "https://docs.fireworks.ai/",
                // It can be any model at all.
                ProviderId::LiteLlm => panic!("nobody knows"),
                ProviderId::ClaudePlan | ProviderId::ChatGpt => panic!("no tools go to it"),
            };
            assert!(row.source.starts_with(official), "{}", row.source);
            assert_eq!(row.as_of.len(), 10, "{}", row.as_of);
            for id in &row.models {
                assert!(ids.contains(&(row.provider, id)), "{id} is not listed");
                assert!(seen.insert((row.provider, id)), "{id} is there twice");
            }
        }
        let prices = Prices::built_in();
        for (provider, id, model) in prices.models() {
            let known = model.tools != Support::Unknown;
            assert_eq!(known, provider != ProviderId::Fireworks, "{id}");
        }
        let of = |provider, id| prices.model(provider, id).tools;
        assert_eq!(of(ProviderId::Anthropic, "claude-opus-5-6"), Support::Yes);
        assert_eq!(of(ProviderId::OpenAi, "gpt-6.2-sol"), Support::No);
        assert_eq!(of(ProviderId::OpenAi, "gpt-5.4"), Support::Yes);
        // The same model behind a proxy may be able to.
        assert_eq!(of(ProviderId::LiteLlm, "gpt-6.2-sol"), Support::Unknown);
    }

    #[test]
    fn each_model_has_a_name_of_its_own_and_each_provider_a_usual_one() {
        let mut names = BTreeSet::new();
        for provider in ProviderId::COMPANIES {
            for row in listed(provider) {
                let name = &row.name;
                assert!(names.insert(name), "{name} is there twice");
                assert!(!name.trim().is_empty(), "{}", row.id);
                assert!(name.chars().count() <= 40, "{name}");
                assert_eq!(name.trim(), name);
            }
            let usual = listed(provider).filter(|row| row.usual).count();
            assert_eq!(usual, 1, "{provider:?}");
        }
        assert_eq!(names.len(), Prices::built_in().models().count());
        assert_eq!(listed(ProviderId::LiteLlm).count(), 0);
    }

    /// The names are the arguments that its program gets.
    #[test]
    fn a_plan_has_models_and_no_price() {
        let rows: Vec<_> = listed(ProviderId::ClaudePlan).collect();
        let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["fable", "opus", "sonnet", "haiku"]);
        assert_eq!(rows.iter().filter(|row| row.usual).count(), 1);
        for row in rows {
            assert!((1..=40).contains(&row.name.chars().count()), "{}", row.name);
            let known = Prices::built_in().model(row.provider, &row.id);
            assert_eq!(known, Model::default(), "{}", row.id);
        }
        // Which ones OpenAI has for a plan it says itself, to somebody who is signed in.
        assert_eq!(listed(ProviderId::ChatGpt).count(), 0);
        // Nothing with a price is a plan's, and the other way round.
        let table = table(TABLE).expect("the table can be read");
        let pays = |provider: ProviderId| provider.pays();
        assert!(
            table
                .model
                .iter()
                .all(|it| pays(it.provider) == Pays::Money)
        );
        assert!(table.plan.iter().all(|it| pays(it.provider) == Pays::Plan));
    }

    #[test]
    fn entered_prices_go_first() {
        let mut prices = Prices::built_in();
        let (listed, known) = prices
            .models()
            .find(|(provider, _, model)| {
                *provider == ProviderId::Anthropic && model.context.is_some()
            })
            .map(|(_, id, model)| (id.to_owned(), *model))
            .expect("one is listed");
        assert_eq!(
            prices.model(ProviderId::Anthropic, "not-listed"),
            Model::default()
        );
        // The same id at another provider is another model.
        assert_eq!(prices.model(ProviderId::OpenAi, &listed), Model::default());

        let mine = Rates::entered(ProviderId::Anthropic, rate("1"), rate("3"), None, None);
        assert_eq!(mine.cache_read, rate("1"));
        assert_eq!(mine.cache_write, rate("2"));
        for id in [listed.as_str(), "not-listed"] {
            prices.set(ProviderId::Anthropic, id, mine);
            let price = prices.model(ProviderId::Anthropic, id).price;
            assert_eq!(price.expect("set").rates, mine);
        }
        // Its size is still known, and that it can use tools.
        let now = prices.model(ProviderId::Anthropic, &listed);
        assert_eq!((now.context, now.tools), (known.context, known.tools));
    }

    #[test]
    fn reserve_is_never_below_the_cost() {
        // Every way to split a prompt over the kinds of input, around the size
        // where the long prices begin, for every listed model.
        for (provider, id, model) in Prices::built_in().models() {
            let price = model.price.expect("listed");
            let edge = price.long.map_or(1_000, |(over, _)| over);
            for bound in [0, 1, 7, edge - 1, edge, edge + 1, edge * 3] {
                for actual in [0, 1, bound / 2, bound.saturating_sub(1), bound] {
                    // A prompt of nothing is one the provider said nothing about.
                    if actual > bound || actual == 0 {
                        continue;
                    }
                    for (read, write) in [(0, 0), (1, 0), (0, 1), (1, 1), (1, 2)] {
                        let cache_read = actual * read / 3;
                        let cache_write = actual * write / 3;
                        for output in [0, 1, 4096] {
                            let usage = Usage {
                                input_tokens: Some(actual - cache_read - cache_write),
                                cache_read_tokens: Some(cache_read),
                                cache_write_tokens: Some(cache_write),
                                output_tokens: Some(output),
                                regional: provider == ProviderId::Anthropic,
                            };
                            let cost = price.of(&usage, output).expect("all known");
                            let reserve = price.reserve(provider, bound, 4096);
                            assert!(cost <= reserve, "{id}: {usage:?} of {bound}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_long_price_is_for_the_whole_request() {
        let price = Price {
            rates: Rates {
                input: rate("1"),
                cache_read: rate("0.10"),
                cache_write: rate("2"),
                output: rate("5"),
            },
            long: Some((
                100,
                Rates {
                    input: rate("2"),
                    cache_read: rate("0.20"),
                    cache_write: rate("4"),
                    output: rate("10"),
                },
            )),
        };
        let usage = |cache_read| Usage {
            input_tokens: Some(50),
            cache_read_tokens: Some(cache_read),
            cache_write_tokens: Some(0),
            output_tokens: Some(10),
            regional: false,
        };
        assert_eq!(price.of(&usage(50), 10), Some(MicroUsd::new(105)));
        // One more token, though it came from the cache.
        assert_eq!(price.of(&usage(51), 10), Some(MicroUsd::new(211)));
    }
}
