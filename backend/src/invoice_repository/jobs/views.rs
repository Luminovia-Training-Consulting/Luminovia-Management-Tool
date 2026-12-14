//! Saved filters and the interactive search use the same normalized fields.
use super::*;
use jiff::{civil::Date, tz::TimeZone};
use serde::Serialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: String,
    p_expected_version: i32,
    p_name: String,
    p_filters: Filters,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remove {
    p_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Filters {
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

async fn rows(db: &mut PgConnection) -> Result<Vec<Value>> {
    let rows=sqlx::query("select id::text,name,filters::text,version,created_at::text,updated_at::text from private.market_views limit 21").fetch_all(db).await?;
    if rows.len() > 20 {
        return Err(ReadError::TooLarge);
    }
    let mut views = Vec::with_capacity(rows.len());
    for r in rows {
        let name = r.try_get::<String, _>("name")?;
        let key = (name.to_lowercase(), r.try_get::<String, _>("id")?);
        let view = json!({"id":key.1,"name":name,"filters":serde_json::from_str::<Value>(r.try_get("filters")?).map_err(|_|INVALID)?,"version":r.try_get::<i32,_>("version")?,
 "created_at":instant(r.try_get("created_at")?)?,"updated_at":instant(r.try_get("updated_at")?)?});
        views.push((key, view));
    }
    views.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(views.into_iter().map(|(_, view)| view).collect())
}
pub(super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Either, false).await?;
    Ok(Value::Array(rows(db).await?))
}
async fn lock(db: &mut PgConnection) -> Result<()> {
    authorize(db, Scope::Either, true).await?;
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('saved-job-views:'||auth.uid()::text,0))",
    )
    .execute(db)
    .await?;
    Ok(())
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
    if let Some(prior) = all.into_iter().find(|r| r["id"] == key) {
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
        let n=sqlx::query("update private.market_write_views set name=$2,filters=$3::text::jsonb,version=$4,updated_at=$6::text::timestamptz
 where id=$1::text::uuid and version=$5").bind(&key).bind(name).bind(filters.to_string()).bind(next).bind(p.p_expected_version).bind(updated_at).execute(&mut *db).await?;
        if n.rows_affected() != 1 {
            return Err(STALE);
        }
    } else {
        if p.p_expected_version != 0 {
            return Err(DENIED);
        }
        if count >= 20 {
            return Err(ReadError::TooLarge);
        }
        sqlx::query("insert into private.market_write_views(id,user_id,name,filters) values ($1::text::uuid,auth.uid(),$2,$3::text::jsonb)").bind(&key).bind(name).bind(filters.to_string()).execute(&mut *db).await?;
    }
    rows(db)
        .await?
        .into_iter()
        .find(|r| r["id"] == key)
        .ok_or(INVALID)
}
pub(super) async fn remove(db: &mut PgConnection, p: Remove) -> Result<Value> {
    let key = id(&p.p_id)?;
    lock(db).await?;
    let existing: Option<i32> = sqlx::query_scalar(
        "select version from private.market_write_views where id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?;
    if existing.ok_or(DENIED)? != p.p_expected_version {
        return Err(STALE);
    }
    sqlx::query("delete from private.market_write_views where id=$1::text::uuid")
        .bind(key)
        .execute(db)
        .await?;
    Ok(Value::Null)
}
