//! Freeze course facts and derive a stable, time-zone independent revision.
//! The digest stays compatible with clients that opened the previous editor.
use super::{
    super::{
        canonical::canonical,
        period::{bounded, stamp},
        training::receipts::epoch,
    },
    *,
};
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    p_course_run_id: String,
}
pub(super) async fn defaults(db: &mut PgConnection, p: Run) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    source(db, &id(&p.p_course_run_id)?).await
}
pub(super) async fn source(db: &mut PgConnection, key: &str) -> Result<Value> {
    let r=sqlx::query("select template_id::text,building_block_id::text,building_block_source_id::text,title,description,syllabus,prerequisites,organisation_id::text,customer_name,delivery_type,venue,time_zone,own_lecturers_only,roster from private.creation_source where id=$1::text::uuid")
 .bind(key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let topics=bounded(sqlx::query_scalar::<_,String>("select topic_id::text from private.creation_topics where id=$1::text::uuid order by topic_id limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    let mut body = json!({"course_run_id":key,"topic_ids":topics,"customer_name":r.try_get::<Option<&str>,_>("customer_name")?.unwrap_or_default(),"location":r.try_get::<Option<&str>,_>("venue")?});
    for field in [
        "template_id",
        "building_block_id",
        "building_block_source_id",
        "title",
        "description",
        "syllabus",
        "prerequisites",
        "organisation_id",
        "delivery_type",
        "time_zone",
    ] {
        body[field] = json!(r.try_get::<Option<&str>, _>(field)?);
    }
    let mut rows = Vec::new();
    let mut tokens = Vec::new();
    for (slot,start,end) in bounded(sqlx::query_as::<_,(String,String,String)>("select id::text,starts_at::text,ends_at::text from private.creation_times s where course_run_id=$1::text::uuid order by s.starts_at,s.id limit 50001")
 .bind(key).fetch_all(db).await?)?{
 rows.push(json!({"source_course_session_id":slot,"starts_at":instant(&start)?,"ends_at":instant(&end)?}));
 tokens.push(format!("[{}, {}, {}]",json!(slot),epoch(stamp(&start)?),epoch(stamp(&end)?)));
 }
    let dates = if tokens.is_empty() {
        "null".to_owned()
    } else {
        format!("[{}]", tokens.join(", "))
    };
    let encoded = format!(r#"{{"source": {}, "sessions": {dates}}}"#, canonical(&body));
    body["source_revision"] = json!(format!("{:x}", Sha256::digest(encoded.as_bytes())));
    body["sessions"] = Value::Array(rows);
    body["company_only_course"] = json!(r.try_get::<bool, _>("own_lecturers_only")?);
    body["has_company_lecturers"] = json!(r.try_get::<bool, _>("roster")?);
    Ok(body)
}

use super::super::{exchange::schedule, period::utc, pricing};
use jiff::{Timestamp, tz::TimeZone};
use std::collections::BTreeSet;
pub(super) mod draft;
mod linked;
mod write;
pub(in crate::invoice_repository) use linked::{Linked, linked};
pub(super) use linked::{Preset, preset};
mod standalone;
pub(in crate::invoice_repository) use standalone::publish_request;
pub(super) use standalone::{Capacity, Commission, Plain, capacity, commission, plain};

fn string<'a>(p: &'a Value, k: &str, fallback: &'a str, max: usize) -> Result<&'a str> {
    let s = match p.get(k) {
        Some(v) => v.as_str().ok_or(BAD)?,
        None => fallback,
    };
    if s.contains('\0') || s.chars().count() > max {
        return Err(BAD);
    }
    Ok(s)
}
fn boolean(p: &Value, k: &str, fallback: bool) -> Result<bool> {
    match p.get(k) {
        Some(v) => v.as_bool().ok_or(BAD),
        None => Ok(fallback),
    }
}
fn amount(v: &Value, max: i64) -> Result<i64> {
    let n = crate::dashboard::cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(0..=max).contains(&n) {
        return Err(BAD);
    }
    Ok(n)
}
fn fields(p: &Value, allowed: &[&str]) -> Result<()> {
    if p.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}
const MAX: i64 = 999_999_999_999;
const DAILY: &str = "platform_share_per_teaching_day";
const FIXED: &str = "platform_share_fixed_total";

struct Access {
    gross: bool,
    own: bool,
    course: bool,
    staff: bool,
}
impl Access {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        authorize(db, Scope::Manager, true).await?;
        let (gross,own,course,staff)=sqlx::query_as("select gross,price_own,exists(select from private.reader_grants where permission='courses.manage'),exists(select from private.reader_roles where role in ('admin','management')) from private.pricing_capabilities").fetch_one(db).await?;
        Ok(Self {
            gross,
            own,
            course,
            staff,
        })
    }
    fn allowed(&self, p: &Value, percent: &Value) -> bool {
        self.gross
            || self.own && (!percent.is_null() || p.get(DAILY).is_some() || p.get(FIXED).is_some())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Model {
    Internal,
    Gross,
    Net,
}
impl Model {
    fn name(self) -> &'static str {
        match self {
            Self::Internal => "company_internal",
            Self::Gross => "commission",
            Self::Net => "legacy_net",
        }
    }
}
struct Plan {
    source: Value,
    price: Value,
    percent: Value,
    model: Model,
    deadline: Option<Timestamp>,
    status: String,
    terms: String,
    contract: bool,
    topics: Vec<String>,
    sessions: Vec<(String, String)>,
}
impl Plan {
    fn new(
        mut facts: Value,
        price: Value,
        percent: Value,
        model: Model,
        linked: bool,
    ) -> Result<Self> {
        let gross = model == Model::Gross;
        let title = string(&price, "title", facts["title"].as_str().ok_or(BAD)?, 200)?
            .trim()
            .to_owned();
        if title.is_empty() {
            return Err(BAD);
        }
        let description = string(
            &price,
            "description",
            facts["description"].as_str().unwrap_or_default(),
            12000,
        )?
        .to_owned();
        facts["title"] = json!(title);
        facts["description"] = json!(description);
        if !matches!(facts["delivery_type"].as_str(), Some("online" | "onsite")) {
            return Err(BAD);
        }
        TimeZone::get(string(&facts, "time_zone", "", 128)?).map_err(|_| BAD)?;
        string(&facts, "location", "", 500)?;
        let sessions = schedule(&facts["sessions"], !linked)?;
        if sessions.is_empty() || sessions.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err(BAD);
        }
        let now = Timestamp::now();
        if sessions[0].0 <= now.as_microsecond() {
            return Err(BAD);
        }
        let deadline = if price["claim_deadline"].is_null() {
            None
        } else {
            publish::when(Some(price["claim_deadline"].as_str().ok_or(BAD)?))?
        };
        if deadline.is_some_and(|d| d <= now || d.as_microsecond() > sessions[0].0) {
            return Err(BAD);
        }
        let fmt = |us| Timestamp::from_microsecond(us).map(utc).map_err(|_| BAD);
        let sessions = sessions
            .into_iter()
            .map(|(a, b)| Ok((fmt(a)?, fmt(b)?)))
            .collect::<Result<Vec<_>>>()?;
        let mut topics = BTreeSet::new();
        if let Some(v) = facts.get("topic_ids") {
            let tags = v.as_array().ok_or(BAD)?;
            if tags.len() > 100 {
                return Err(BAD);
            }
            for item in tags {
                topics.insert(id(item.as_str().ok_or(BAD)?)?);
            }
        }
        let status = string(
            &price,
            "status",
            if !linked && model != Model::Net {
                "published"
            } else {
                "draft"
            },
            12,
        )?
        .to_owned();
        if !matches!(status.as_str(), "published" | "draft") {
            return Err(BAD);
        }
        let terms = string(
            &price,
            "terms",
            if !linked && model != Model::Net {
                "Accepted lecturer assignment terms."
            } else {
                ""
            },
            if linked { 10000 } else { 12000 },
        )?
        .to_owned();
        if !linked && model != Model::Net && terms.trim().is_empty() {
            return Err(BAD);
        }
        let contract =
            model != Model::Internal && boolean(&price, "requires_contract", linked || gross)?;
        let unit = string(&price, "rate_unit", "", 32)?;
        if !matches!(
            unit,
            "fixed_total" | "per_day" | "per_hour" | "per_teaching_unit"
        ) || !matches!(
            price["currency"].as_str(),
            Some("EUR" | "AUD" | "USD" | "CHF")
        ) {
            return Err(BAD);
        }
        let (rate, total) = if gross {
            ("gross_amount", "gross_total_amount")
        } else {
            ("amount", "total_amount")
        };
        let rate = amount(&price[rate], MAX)?;
        let total = amount(&price[total], MAX)?;
        if (unit == "fixed_total" && rate != total)
            || (gross && (rate == 0 || total == 0))
            || (!gross && (price.get(DAILY).is_some() || price.get(FIXED).is_some()))
        {
            return Err(BAD);
        }
        if !percent.is_null() {
            amount(&percent, 10000)?;
        }
        Ok(Self {
            source: facts,
            price,
            model,
            percent,
            deadline,
            status,
            terms,
            contract,
            topics: topics.into_iter().collect(),
            sessions,
        })
    }
}
async fn client_lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('client-request:'||auth.uid()::text,0))",
    )
    .execute(db)
    .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, event: &str, facts: Value) -> Result<()> {
    sqlx::query("insert into private.create_job_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)").bind(event).bind(key).bind(facts.to_string()).execute(db).await?;
    Ok(())
}
