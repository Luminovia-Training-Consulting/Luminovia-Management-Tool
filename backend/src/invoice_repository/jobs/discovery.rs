//! An offer is quoted against the requesting account and its schedule.
//! Only the selected page is expanded into wire objects.
use super::{
    super::{
        access::release_time,
        canonical::canonical,
        period::{bounded, midnight, stamp, utc},
        pricing::{money, quote::Offer},
        records::cents,
        training::{delivery_view::summaries, receipts::fingerprint},
    },
    views::Filters,
    *,
};
use crate::platform_split::Budget;
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::collections::HashMap;
mod dashboard;
mod ranking;
pub(super) mod references;
pub(super) use dashboard::dashboard;
pub(super) use ranking::{Search, search};
const LIMIT: i64 = super::super::MAX_PAYMENTS as i64 + 1;

pub(super) async fn board(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let jobs=sqlx::query("select id::text,title,status,lifecycle_version,capacity::int from private.discovery_jobs where manager order by created_at desc,discovery_jobs.id limit 500").fetch_all(&mut *db).await?;
    let ids = jobs
        .iter()
        .map(|j| j.try_get::<String, _>(0))
        .collect::<sqlx::Result<Vec<_>>>()?;
    let mut counts = HashMap::<String, usize>::new();
    for (job,status) in bounded(sqlx::query_as::<_,(String,String)>("select job_id::text,status from private.dispatch_bookings where job_id=any($1::text[]::uuid[]) limit $2").bind(ids).bind(LIMIT).fetch_all(db).await?)?{
 *counts.entry(job).or_default()+=usize::from(status=="confirmed");
 }
    let mut out = vec![];
    for j in jobs {
        let key: &str = j.try_get(0)?;
        out.push(json!({"id":key,"title":j.try_get::<&str,_>(1)?,"status":j.try_get::<&str,_>(2)?,"version":j.try_get::<i32,_>(3)?,"capacity":j.try_get::<i32,_>(4)?,"confirmed_count":counts.get(key).copied().unwrap_or_default(),"can_transition":!counts.contains_key(key)}));
    }
    Ok(Value::Array(out))
}

struct Viewer {
    row: PgRow,
    now: Timestamp,
    claim: bool,
}
impl Viewer {
    async fn load(db: &mut PgConnection, detail: bool) -> Result<Self> {
        let now = Timestamp::now();
        let row=sqlx::query("select id::text,teacher,manager,admin,senior,mode,percent::text,daily_rate::text,currency,compensation_version,policy_version::text from private.discovery_identity").fetch_optional(db).await?.ok_or(DENIED)?;
        let manager: bool = row.try_get("manager")?;
        let teacher: bool = row.try_get("teacher")?;
        if !detail && !(manager || teacher) {
            return Err(DENIED);
        }
        Ok(Self {
            now,
            claim: teacher || (manager && row.try_get("admin")?),
            row,
        })
    }
    fn context(&self, filters: &Value) -> Result<String> {
        let role = if self.claim {
            candidates::role_version(1, &self.row)?.to_string()
        } else {
            "manager".to_owned()
        };
        let policy = self
            .row
            .try_get::<Option<&str>, _>("policy_version")?
            .unwrap_or("unconfigured");
        let actor: &str = self.row.try_get("id")?;
        let context = fingerprint(&format!("{actor}:{role}:{policy}"));
        Ok(fingerprint(&format!("{}:{context}", canonical(filters))))
    }
}

struct Subject {
    id: String,
    de: String,
    en: String,
    aliases: Vec<String>,
}
struct Entry {
    job: PgRow,
    slots: Vec<PgRow>,
    times: Vec<(Timestamp, Timestamp)>,
    subjects: Vec<Subject>,
    confirmed: i32,
    fee: Option<Budget>,
    version: i32,
    reveal: Option<Timestamp>,
}
impl Entry {
    fn key(&self) -> Result<&str> {
        Ok(self.job.try_get("id")?)
    }
    fn text(&self, key: &str) -> Result<&str> {
        Ok(self.job.try_get(key)?)
    }
    fn optional(&self, key: &str) -> Result<Option<&str>> {
        Ok(self.job.try_get(key)?)
    }
    fn date(&self, key: &str) -> Result<Option<Timestamp>> {
        self.optional(key)?.map(stamp).transpose()
    }
    fn flag(&self, key: &str) -> Result<bool> {
        Ok(self.job.try_get(key)?)
    }
    fn capacity(&self) -> Result<i32> {
        Ok(self.job.try_get("capacity")?)
    }
    fn open(&self, now: Timestamp) -> Result<bool> {
        Ok(self.text("status")? == "published"
            && self.date("claim_deadline")?.is_none_or(|d| d > now)
            && self.times.first().is_some_and(|(s, _)| *s > now)
            && self.confirmed < self.capacity()?)
    }
    fn quote(&mut self, actor: &Viewer) -> Result<()> {
        if !self.flag("visible")? {
            return Ok(());
        }
        let split = self.optional("pricing_mode")? == Some("role_split");
        if split && actor.claim {
            self.version = candidates::terms(&self.job, &actor.row)?
        }
        if self.flag("company_internal")? {
            return Ok(());
        }
        self.fee = if !split {
            Some(Budget {
                rate: cents(self.text("amount")?)?,
                total: cents(self.text("total_amount")?)?,
            })
        } else if actor.claim {
            Offer::from_times(&self.job, &self.slots, &self.times)?.for_teacher(&actor.row)?
        } else {
            None
        };
        Ok(())
    }
    fn render(&self, card: bool, delivery: Value) -> Result<Value> {
        let limited = !self.flag("visible")?;
        let hidden = !limited && !self.flag("released")?;
        let published = self.text("status")? == "published";
        let description = self.text("description")?;
        let preview = if card && description.chars().nth(480).is_some() {
            format!("{}…", description.chars().take(480).collect::<String>())
        } else {
            description.to_owned()
        };
        let mut item = json!({"id":self.key()?,"title":self.text("title")?,"description":preview,
 "customer_name":self.optional("customer_name")?.unwrap_or_default(),"location":self.optional("location")?.unwrap_or_default(),
 "delivery_type":self.text("delivery_type")?,"time_zone":self.text("time_zone")?,"status":self.text("status")?,
 "currency":self.text("currency")?,"total_amount":self.fee.as_ref().map(|f|money(f.total.into())).transpose()?});
        if limited {
            item["dispatch_only"] = json!(true)
        } else {
            item["customer_hidden"] = json!(hidden);
            item["company_internal"] = json!(self.flag("company_internal")?);
            item["delivery_summary"] = delivery;
            item["urgent_reopened_at"] = json!(self.date("urgent_reopened_at")?.map(utc));
        }
        if card {
            item["first_starts_at"] = json!(self.times.first().map(|p| utc(p.0)));
            item["session_count"] = json!(self.times.len());
            return Ok(item);
        }
        if !limited {
            item["customer_reveal_at"] = json!(self.reveal.map(utc))
        }
        let mut sessions = Vec::with_capacity(self.times.len());
        for (r, &(start, end)) in self.slots.iter().zip(&self.times) {
            sessions.push(json!({"id":r.try_get::<&str,_>("id")?,"job_id":self.key()?,"starts_at":utc(start),"ends_at":utc(end)}));
        }
        let requirements: Vec<_> = self
            .subjects
            .iter()
            .map(|s| json!({"topic_id":s.id}))
            .collect();
        let capacity = self.capacity()?;
        let extra = json!({"amount":self.fee.as_ref().map(|f|money(f.rate.into())).transpose()?,"rate_unit":self.text("rate_unit")?,
 "terms":self.optional("terms")?.unwrap_or_default(),"terms_version":self.version,"requires_contract":self.job.try_get::<Option<bool>,_>("requires_contract")?.unwrap_or_default(),
 "claim_deadline":self.date("claim_deadline")?.map(utc),"capacity":capacity,"capacity_basis":self.text("capacity_basis")?,
 "created_at":instant(self.text("created_at")?)?,"job_sessions":sessions,"job_requirements":requirements,"confirmed_count":self.confirmed,
 "open_positions":if published{(capacity-self.confirmed).max(0)}else{0}});
        if let (Value::Object(target), Value::Object(extra)) = (&mut item, extra) {
            target.extend(extra)
        }
        Ok(item)
    }
}

async fn load(
    db: &mut PgConnection,
    key: Option<&str>,
    active: bool,
    exclude_own: bool,
) -> Result<HashMap<String, Entry>> {
    let rows=bounded(sqlx::query("select j.id::text,j.title,j.description,j.delivery_type,j.time_zone,j.status,j.currency,j.capacity::int,j.capacity_basis,
 j.rate_unit,j.created_at::text,j.terms_version,j.company_internal,j.visible,j.released,j.assigned,
 j.lifecycle_version,c.customer_name,c.location,c.course_run_id::text,c.created_by::text,t.terms,t.requires_contract,t.claim_deadline::text,t.urgent_reopened_at::text,
 t.amount::text,t.total_amount::text,t.pricing_mode,t.gross_amount::text,t.gross_total_amount::text,t.regular_percent::text,
 t.senior_percent::text,t.platform_percent_override::text,t.platform_share_fixed_total::text,t.platform_share_per_teaching_day::text,t.training_components::text
 from private.discovery_jobs j left join private.discovery_customers c using(id) left join private.discovery_terms t using(id)
 where (($1::text is null and j.visible) or j.id=$1::text::uuid) and (not $2 or j.status='published') and (not $3 or not (j.assigned and j.teacher)) limit $4")
 .bind(key).bind(active).bind(exclude_own).bind(LIMIT).fetch_all(&mut *db).await?)?;
    let mut entries = HashMap::with_capacity(rows.len());
    for job in rows {
        entries.insert(
            job.try_get::<String, _>("id")?,
            Entry {
                version: job.try_get("terms_version")?,
                job,
                slots: vec![],
                times: vec![],
                subjects: vec![],
                confirmed: 0,
                fee: None,
                reveal: None,
            },
        );
    }
    if entries.is_empty() {
        return Ok(entries);
    }
    let keys: Vec<_> = entries.keys().cloned().collect();
    for row in bounded(sqlx::query("select id::text,job_id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode,course_session_id::text from private.discovery_times s where job_id=any($1::text[]::uuid[]) limit $2").bind(&keys).bind(LIMIT).fetch_all(&mut *db).await?)?{
 let entry=entries.get_mut(row.try_get::<&str,_>("job_id")?).ok_or(INVALID)?;
 entry.slots.push(row);
 }
    for entry in entries.values_mut() {
        let ordered = crate::invoice_repository::scheduled::OrderedSlots::new(std::mem::take(
            &mut entry.slots,
        ))?;
        entry.slots = ordered.rows;
        entry.times = ordered.times;
    }
    for row in bounded(sqlx::query("select job_id::text,topic_id::text,label_de,label_en,aliases::text[] from private.discovery_subjects where job_id=any($1::text[]::uuid[]) order by topic_id limit $2").bind(&keys).bind(LIMIT).fetch_all(&mut *db).await?)?{
 entries.get_mut(row.try_get::<&str,_>(0)?).ok_or(INVALID)?.subjects.push(Subject{id:row.try_get(1)?,de:row.try_get(2)?,en:row.try_get(3)?,aliases:row.try_get::<Option<Vec<String>>,_>(4)?.unwrap_or_default()});
 }
    for job in bounded(sqlx::query_scalar::<_,String>("select job_id::text from private.dispatch_capacity where job_id=any($1::text[]::uuid[]) limit $2").bind(&keys).bind(LIMIT).fetch_all(db).await?)?{
 entries.get_mut(&job).ok_or(INVALID)?.confirmed+=1;
 }
    Ok(entries)
}
pub(super) async fn detail(db: &mut PgConnection, p: Job) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let actor = Viewer::load(db, true).await?;
    let mut job = load(db, Some(&key), false, false)
        .await?
        .remove(&key)
        .ok_or(DENIED)?;
    job.quote(&actor)?;
    if !job.flag("visible")? {
        return job.render(false, Value::Null);
    }
    if !job.flag("released")? && job.flag("assigned")? {
        if let Some(row)=sqlx::query("select id::text,default_mode,default_hours,mode,lead_hours from private.reader_release_inputs_v2 where job_id=$1::text::uuid").bind(&key).fetch_optional(&mut *db).await?{
 job.reveal=release_time(db,&row).await?.filter(|t|*t>actor.now);
 }
    }
    let summary = summaries(db, std::slice::from_ref(&key))
        .await?
        .remove(&key)
        .ok_or(DENIED)?;
    job.render(false, summary)
}
