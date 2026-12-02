//! The API's answers, with the keys that choose a plan, and the parameters of its calls.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// One API on the sheet, as `GET /apis` gives it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct Api {
    /// Its name, as `Employee email`.
    #[serde(deserialize_with = "text")]
    pub api: String,
    /// Its slug, as `email-finder`: the words of its sheet's address on datacircle.dev.
    #[serde(deserialize_with = "text")]
    pub slug: String,
    /// How many plans it has.
    #[serde(deserialize_with = "count")]
    pub plans: u64,
    /// How many providers it has.
    #[serde(deserialize_with = "count")]
    pub providers: u64,
    /// Its sheet on datacircle.dev, its plans and their prices.
    pub sheet_page: Option<String>,
    /// Its best page on datacircle.dev, which ranks its providers. `None` where it has none.
    pub best_page: Option<String>,
    /// The plan its sheet ranks first.
    pub best: Option<TopPlan>,
}

/// The plan an API's sheet ranks first.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct TopPlan {
    /// Who sells it.
    #[serde(deserialize_with = "text")]
    pub provider: String,
    /// Its name on the provider's pricing page.
    #[serde(deserialize_with = "text")]
    pub plan: String,
    /// Its score out of 100. `None` until its call is benchmarked.
    #[serde(deserialize_with = "number")]
    pub score: Option<f64>,
    /// What 1,000 items cost on it, in dollars. `None` with no public price.
    #[serde(deserialize_with = "number")]
    pub per_thousand: Option<f64>,
}

/// One plan of one API, with the keys that choose a plan. [`raw`](Plan::raw) holds it as the API gave it, with its
/// every other key (about 90: its terms, its limits, its fields...), and it serializes as the API gave it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Plan {
    /// Who sells it.
    pub provider: String,
    /// Its API's name.
    pub api: String,
    /// Its name on the provider's pricing page.
    pub plan: String,
    /// Its place among its API's scored plans, 1 the best. `None` on a plan with no score.
    pub rank: Option<u64>,
    /// Its score out of 100 on Datacircle's benchmark. `None` until its call is benchmarked.
    pub score: Option<f64>,
    /// What 1,000 items cost on it, in dollars. `None` with no public price.
    pub per_thousand: Option<f64>,
    /// What 1,000 items it has no answer for cost, in dollars.
    pub not_found_per_thousand: Option<f64>,
    /// How you pay: `free`, `monthly`, `one-time`, `contact`...
    pub billing: String,
    /// The plan's price, in [`currency`](Plan::currency).
    pub pay: Option<f64>,
    /// The currency of [`pay`](Plan::pay).
    pub currency: String,
    /// The provider's website.
    pub website: String,
    /// The provider's pricing page.
    pub pricing_page: String,
    /// The plan's own page on datacircle.dev.
    pub page: String,
    /// The plan as the API gave it, every key. What each means: <https://datacircle.dev/fields>
    pub raw: Map<String, Value>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PlanKeys {
    #[serde(deserialize_with = "text")]
    provider: String,
    #[serde(deserialize_with = "text")]
    api: String,
    #[serde(deserialize_with = "text")]
    plan: String,
    #[serde(deserialize_with = "whole")]
    rank: Option<u64>,
    #[serde(deserialize_with = "number")]
    score: Option<f64>,
    #[serde(deserialize_with = "number")]
    per_thousand: Option<f64>,
    #[serde(deserialize_with = "number")]
    not_found_per_thousand: Option<f64>,
    #[serde(deserialize_with = "text")]
    billing: String,
    #[serde(deserialize_with = "number")]
    pay: Option<f64>,
    #[serde(deserialize_with = "text")]
    currency: String,
    #[serde(deserialize_with = "text")]
    website: String,
    #[serde(deserialize_with = "text")]
    pricing_page: String,
    #[serde(deserialize_with = "text")]
    page: String,
}

impl<'de> Deserialize<'de> for Plan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let plan = Value::Object(Map::deserialize(deserializer)?);
        let keys = PlanKeys::deserialize(&plan).map_err(serde::de::Error::custom)?;
        let Value::Object(raw) = plan else {
            unreachable!("a plan is an object")
        };
        Ok(Self {
            provider: keys.provider,
            api: keys.api,
            plan: keys.plan,
            rank: keys.rank,
            score: keys.score,
            per_thousand: keys.per_thousand,
            not_found_per_thousand: keys.not_found_per_thousand,
            billing: keys.billing,
            pay: keys.pay,
            currency: keys.currency,
            website: keys.website,
            pricing_page: keys.pricing_page,
            page: keys.page,
            raw,
        })
    }
}

impl Serialize for Plan {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.raw.serialize(serializer)
    }
}

/// An API's plans, best first, as `GET /apis/{slug}/best` gives them.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct BestPlans {
    /// The API's name.
    #[serde(deserialize_with = "text")]
    pub api: String,
    /// Its slug.
    #[serde(deserialize_with = "text")]
    pub slug: String,
    /// Its sheet on datacircle.dev.
    pub sheet_page: Option<String>,
    /// Its best page on datacircle.dev.
    pub best_page: Option<String>,
    /// How many plans the API has.
    #[serde(deserialize_with = "count")]
    pub total: u64,
    /// Its plans, best first.
    pub plans: Vec<Plan>,
}

/// The plans a search found, as `GET /plans` gives them.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct PlanSearch {
    /// How many plans were found.
    #[serde(deserialize_with = "count")]
    pub total: u64,
    /// How many found plans were skipped first.
    #[serde(deserialize_with = "count")]
    pub offset: u64,
    /// The API's sheet, when the search is one API's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet_page: Option<String>,
    /// The API's best page, when the search is one API's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_page: Option<String>,
    /// The plans, up to the search's limit.
    pub plans: Vec<Plan>,
}

/// One provider on each API it sells, as `GET /providers/{slug}` gives it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct Provider {
    /// Its name.
    #[serde(deserialize_with = "text")]
    pub provider: String,
    /// Its slug, as `bright-data`.
    #[serde(deserialize_with = "text")]
    pub slug: String,
    /// Its website.
    #[serde(deserialize_with = "text")]
    pub website: String,
    /// The APIs it sells.
    pub apis: Vec<ProviderApi>,
}

/// One API a provider sells, and its rank there.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
#[non_exhaustive]
pub struct ProviderApi {
    /// The API's name.
    #[serde(deserialize_with = "text")]
    pub api: String,
    /// Its slug.
    #[serde(deserialize_with = "text")]
    pub slug: String,
    /// The provider's place among the API's providers, 1 the best. `None` where none of its plans has a rank.
    #[serde(deserialize_with = "whole")]
    pub rank: Option<u64>,
    /// The API's sheet on datacircle.dev.
    pub sheet_page: Option<String>,
    /// The API's best page on datacircle.dev.
    pub best_page: Option<String>,
    /// How many plans the provider has on the API.
    #[serde(deserialize_with = "count")]
    pub plan_count: u64,
    /// Its plans there, best first, as [`ProviderPlans`] asked: none with [`ProviderPlans::None`].
    pub plans: Vec<Plan>,
}

/// `GET /plans`' parameters. Every plan when left as it is.
///
/// ```
/// use rocket_datacircle::{Search, Sort};
///
/// let search = Search::new().api("email-finder").sort(Sort::Price).limit(5);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    /// Only this API's plans: its name or slug, as `email-finder`, in any case.
    pub api: Option<String>,
    /// Words that must all appear in the provider's or plan's name, as `bright data`.
    pub query: Option<String>,
    /// The order: by score when `None`.
    pub sort: Option<Sort>,
    /// How many plans to give, 1 to 50. 10 when `None`.
    pub limit: Option<u32>,
    /// How many found plans to skip first. 0 when `None`.
    pub offset: Option<u32>,
}

impl Search {
    /// Every plan, by score.
    pub fn new() -> Self {
        Self::default()
    }

    /// Only this API's plans: its name or slug.
    pub fn api(mut self, api: impl Into<String>) -> Self {
        self.api = Some(api.into());
        self
    }

    /// Words that must all appear in the provider's or plan's name.
    pub fn query(mut self, query: impl Into<String>) -> Self {
        self.query = Some(query.into());
        self
    }

    /// The order.
    pub fn sort(mut self, sort: Sort) -> Self {
        self.sort = Some(sort);
        self
    }

    /// How many plans to give, 1 to 50.
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    /// How many found plans to skip first.
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset = Some(offset);
        self
    }

    pub(crate) fn query_pairs(&self) -> Vec<(&'static str, String)> {
        let mut query = Vec::new();
        for (key, value) in [("api", &self.api), ("query", &self.query)] {
            if let Some(value) = value.as_deref().filter(|value| !value.is_empty()) {
                query.push((key, value.to_owned()));
            }
        }
        if let Some(sort) = self.sort {
            query.push(("sort", sort.as_str().to_owned()));
        }
        if let Some(limit) = self.limit {
            query.push(("limit", limit.to_string()));
        }
        if let Some(offset) = self.offset {
            query.push(("offset", offset.to_string()));
        }
        query
    }
}

/// The order of a search's plans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    /// Best first, as on the sheet. Each API's plans stay together. Plans with no score come last.
    Score,
    /// The provider's name, A to Z.
    Provider,
    /// $ per 1,000, lowest first.
    Price,
}

impl Sort {
    /// Its word in the API's query.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Score => "score",
            Self::Provider => "provider",
            Self::Price => "price",
        }
    }
}

/// Which of a provider's plans each of its APIs gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProviderPlans {
    /// Every one.
    #[default]
    All,
    /// Its best plan there alone.
    Best,
    /// No plans: each API's rank and plan count alone.
    None,
}

impl ProviderPlans {
    /// Its word in the API's query.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Best => "best",
            Self::None => "none",
        }
    }
}

/// Text, from a string, a number or null (empty).
fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(text) => text,
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    })
}

/// A number, `None` from null or anything else.
fn number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_f64())
}

/// A whole number, `None` from null or anything else.
fn whole<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
    Ok(Value::deserialize(deserializer)?.as_u64())
}

/// A count, 0 from null or anything else.
fn count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    Ok(whole(deserializer)?.unwrap_or(0))
}
