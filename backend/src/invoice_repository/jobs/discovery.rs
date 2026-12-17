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
mod dao;
mod dashboard;
mod ranking;
pub(super) mod references;
pub(super) use dashboard::dashboard;
pub(super) use ranking::{Search, search};
const LIMIT: i64 = super::super::MAX_PAYMENTS as i64 + 1;

pub(super) async fn board(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let jobs = dao::board(db).await?;
    let ids: Vec<_> = jobs.iter().map(|j| j.id.as_str()).collect();
    let mut counts = HashMap::<String, usize>::with_capacity(ids.len());
    dao::bookings(db, &ids, |job, status| {
        if let Some(count) = counts.get_mut(job) {
            *count += usize::from(status == "confirmed");
        } else {
            counts.insert(job.to_owned(), usize::from(status == "confirmed"));
        }
    })
    .await?;
    let out = jobs
        .into_iter()
        .map(|j| {
            let count = counts.get(&j.id);
            json!({"id":j.id,"title":j.title,"status":j.status,"version":j.version,
            "capacity":j.capacity,"confirmed_count":count.copied().unwrap_or_default(),
            "can_transition":count.is_none()})
        })
        .collect();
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
        let row = dao::identity(db).await?.ok_or(DENIED)?;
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
    let rows = dao::jobs(db, key, active, exclude_own).await?;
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
    dao::slots(db, &keys, |row| {
        let entry = entries
            .get_mut(row.try_get::<&str, _>("job_id")?)
            .ok_or(INVALID)?;
        entry.slots.push(row);
        Ok(())
    })
    .await?;
    for entry in entries.values_mut() {
        let ordered = crate::invoice_repository::scheduled::OrderedSlots::new(std::mem::take(
            &mut entry.slots,
        ))?;
        entry.slots = ordered.rows;
        entry.times = ordered.times;
    }
    dao::subjects(db, &keys, |key, subject| {
        entries.get_mut(key).ok_or(INVALID)?.subjects.push(subject);
        Ok(())
    })
    .await?;
    dao::capacity(db, &keys, |key| {
        entries.get_mut(key).ok_or(INVALID)?.confirmed += 1;
        Ok(())
    })
    .await?;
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
    if !job.flag("released")? && job.flag("assigned")?
        && let Some(row) = dao::release(db, &key).await? {
            job.reveal = release_time(db, &row).await?.filter(|t| *t > actor.now);
        }
    let summary = summaries(db, std::slice::from_ref(&key))
        .await?
        .remove(&key)
        .ok_or(DENIED)?;
    job.render(false, summary)
}
