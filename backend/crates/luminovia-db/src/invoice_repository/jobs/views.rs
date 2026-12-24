//! Saved filters and the interactive search use the same normalized fields.
use super::*;
use jiff::{civil::Date, tz::TimeZone};
use serde::Serialize;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveJobViewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_id: String,
    p_expected_version: i32,
    p_name: String,
    p_filters: Filters,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RemoveJobViewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Remove {
    p_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize, Serialize, Default)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobViewFilters"))]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Filters {
    pub q: String,
    pub customer: String,
    pub topic_ids: Vec<String>,
    pub delivery: String,
    pub status: String,
    pub from: String,
    pub to: String,
    #[serde(default = "zone")]
    pub zone: String,
    pub currency: String,
    pub unit: String,
    pub min_total: Option<f64>,
    pub max_total: Option<f64>,
    pub min_rate: Option<f64>,
    pub max_rate: Option<f64>,
    pub min_hours: Option<f64>,
    pub max_hours: Option<f64>,
    pub available_only: bool,
    pub include_history: bool,
    #[serde(default = "sort")]
    pub sort: String,
}
fn zone() -> String {
    "Europe/Berlin".into()
}
fn sort() -> String {
    "soonest".into()
}
impl Filters {
    pub(super) fn normalized(mut self) -> Result<Self> {
        if self.q.chars().count() > 160
            || self.customer.chars().count() > 120
            || self.q.contains('\0')
            || self.customer.contains('\0')
            || self.topic_ids.len() > 20
            || TimeZone::get(&self.zone).is_err()
            || !matches!(
                self.delivery.as_str(),
                "" | "online" | "onsite" | "mixed" | "hybrid"
            )
            || !matches!(
                self.status.as_str(),
                "" | "draft" | "published" | "filled" | "archived"
            )
            || !matches!(self.currency.as_str(), "" | "EUR" | "AUD" | "USD" | "CHF")
            || !matches!(
                self.unit.as_str(),
                "" | "per_day" | "per_hour" | "per_teaching_unit" | "fixed_total"
            )
            || !matches!(
                self.sort.as_str(),
                "newest"
                    | "oldest"
                    | "soonest"
                    | "total_asc"
                    | "total_desc"
                    | "rate_asc"
                    | "rate_desc"
                    | "duration_asc"
                    | "title"
                    | "customer_asc"
                    | "topic_de_asc"
                    | "topic_en_asc"
            )
        {
            return Err(BAD);
        }
        for topic in &mut self.topic_ids {
            *topic = id(topic)?;
        }
        self.topic_ids.sort_unstable();
        if self.topic_ids.windows(2).any(|p| p[0] == p[1]) {
            return Err(BAD);
        }
        for v in [&self.from, &self.to] {
            if !v.is_empty()
                && (v.len() != 10
                    || v.starts_with("0000")
                    || v.parse::<Date>().map_err(|_| BAD)?.to_string() != *v)
            {
                return Err(BAD);
            }
        }
        if !self.to.is_empty() && self.from > self.to {
            return Err(BAD);
        }
        for (min, max) in [
            (self.min_total, self.max_total),
            (self.min_rate, self.max_rate),
            (self.min_hours, self.max_hours),
        ] {
            if [min, max]
                .into_iter()
                .flatten()
                .any(|v| !(0.0..=1_000_000_000.0).contains(&v))
                || min.zip(max).is_some_and(|(lo, hi)| lo > hi)
            {
                return Err(BAD);
            }
        }
        let rate =
            self.min_rate.is_some() || self.max_rate.is_some() || self.sort.starts_with("rate_");
        let total =
            self.min_total.is_some() || self.max_total.is_some() || self.sort.starts_with("total_");
        if (rate && self.unit.is_empty()) || ((rate || total) && self.currency.is_empty()) {
            return Err(BAD);
        }
        Ok(self)
    }
}

mod dao;
fn render((id, name, filters, version, created, updated): dao::Saved) -> Result<Value> {
    let filters = serde_json::from_str::<Value>(&filters).map_err(|_| INVALID)?;
    Ok(
        json!({"id":id,"name":name,"filters":filters,"version":version,"created_at":instant(&created)?,"updated_at":instant(&updated)?}),
    )
}
async fn rows(db: &mut PgConnection) -> Result<Vec<dao::Saved>> {
    let rows = dao::list(db).await?;
    if rows.len() > 20 {
        return Err(ReadError::TooLarge);
    }
    Ok(rows)
}
pub(super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Either, false).await?;
    let mut views = rows(db).await?;
    views.sort_by_cached_key(|r| (r.1.to_lowercase(), r.0.clone()));
    Ok(Value::Array(
        views.into_iter().map(render).collect::<Result<_>>()?,
    ))
}
async fn lock(db: &mut PgConnection) -> Result<()> {
    authorize(db, Scope::Either, true).await?;
    dao::lock(db).await
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let key = id(&p.p_id)?;
    let name = p.p_name.trim_matches(' ');
    if p.p_expected_version < 0
        || !(1..=80).contains(&name.chars().count())
        || p.p_name.chars().any(char::is_control)
    {
        return Err(BAD);
    }
    let filters = serde_json::to_value(p.p_filters.normalized()?).map_err(|_| BAD)?;
    lock(db).await?;
    let all = rows(db).await?;
    let count = all.len();
    if let Some(prior) = all.into_iter().find(|r| r.0 == key) {
        let prior = render(prior)?;
        if p.p_expected_version == 0
            && prior["version"] == 1
            && prior["name"] == name
            && prior["filters"] == filters
        {
            return Ok(prior);
        }
        if prior["version"] != p.p_expected_version {
            return Err(STALE);
        }
        let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
        let updated_at = jiff::Timestamp::now().to_string();
        if !dao::update(
            db,
            &key,
            name,
            filters.to_string(),
            p.p_expected_version,
            next,
            updated_at,
        )
        .await?
        {
            return Err(STALE);
        }
    } else {
        if p.p_expected_version != 0 {
            return Err(DENIED);
        }
        if count >= 20 {
            return Err(ReadError::TooLarge);
        }
        dao::insert(db, &key, name, filters.to_string()).await?;
    }
    render(dao::get(db, &key).await?.ok_or(INVALID)?)
}
pub(super) async fn remove(db: &mut PgConnection, p: Remove) -> Result<Value> {
    let key = id(&p.p_id)?;
    lock(db).await?;
    let existing = dao::locked_version(db, &key).await?;
    if existing.ok_or(DENIED)? != p.p_expected_version {
        return Err(STALE);
    }
    if !dao::remove(db, &key, p.p_expected_version).await? {
        return Err(STALE);
    }
    Ok(Value::Null)
}
