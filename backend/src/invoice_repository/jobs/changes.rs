//! Assignment change cases and shared scheduling. Retrieve just one cursor
//! page before loading the corresponding course and group dependencies.
use super::super::period::{bounded, stamp, utc};
use super::*;
use jiff::Timestamp;
use sqlx::postgres::PgRow;
use std::collections::{BTreeSet, HashMap};
mod detail;
pub(in crate::invoice_repository) use detail::desk;
mod schedule;
pub(in crate::invoice_repository) use schedule::{
    GroupCapacity, MAX_GROUP, SchedulePhase, restricted, staffing_allows_change,
};
mod source;
pub(super) use detail::{Detail, Link, candidates, details, linked};
mod amounts;
pub(super) mod company;
pub(super) mod consent;
pub(super) mod draft;
mod validation;
use source::{Actor, Source};
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get(k)?)
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
// An unlinked request, an unknown kind or an absent/mismatched run ID
// must block a correction. A job without a client request is unaffected.
pub(in crate::invoice_repository) fn external_request(row: &PgRow) -> Result<bool> {
    Ok(flag(row, "requested")?
        && (row.try_get::<Option<bool>, _>("request_kind_matches")? != Some(true)
            || row.try_get::<Option<bool>, _>("request_run_matches")? != Some(true)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_history: Option<bool>,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
    p_job_id: Option<String>,
    p_claim_id: Option<String>,
    #[serde(default)]
    p_company_only: bool,
}
#[derive(Default)]
struct Group {
    required: usize,
    accepted: usize,
    applied: usize,
    blocked: bool,
    needs_finance: bool,
    needs_gross: bool,
}
impl Group {
    fn status(&self) -> &'static str {
        if self.applied == self.required {
            "applied"
        } else if self.blocked {
            "blocked"
        } else if self.accepted == self.required {
            "ready"
        } else {
            "awaiting_consent"
        }
    }
    fn view(&self) -> Value {
        json!({"state":self.status(),"required":self.required,"accepted":self.accepted})
    }
}
#[derive(Default)]
struct Context {
    courses: HashMap<String, schedule::Course>,
    groups: HashMap<String, Group>,
}
impl Context {
    async fn load(db: &mut PgConnection, rows: &[PgRow]) -> Result<Self> {
        let mut courses = BTreeSet::new();
        let mut groups = BTreeSet::new();
        for r in rows {
            if let Some(key) = optional(r, "run_id")? {
                courses.insert(id(key)?);
            }
            if let Some(key) = optional(r, "group_id")? {
                groups.insert(id(key)?);
            }
        }
        let mut ctx = Self {
            courses: schedule::load(db, courses.into_iter().collect()).await?,
            ..Self::default()
        };
        if !groups.is_empty() {
            for r in bounded(sqlx::query("select group_id::text,id::text,status::text,run_id,shared_schedule_offer_hash,repriced,commissioned from private.change_group where group_id=any($1::text[]::uuid[]) limit 50001").bind(groups.into_iter().collect::<Vec<_>>()).fetch_all(db).await?)?{
 let key=text(&r,"group_id")?;
 let group=ctx.groups.entry(key.to_owned()).or_default();
 group.required+=1;
 if flag(&r,"repriced")?{if flag(&r,"commissioned")?{group.needs_gross=true;}else{group.needs_finance=true;}}
 let status=text(&r,"status")?;
 group.accepted+=usize::from(matches!(status,"applied"|"accepted"));
 group.applied+=usize::from(status=="applied");
 group.blocked|=matches!(status,"rejected"|"withdrawn");
 if key==text(&r,"id")?&&let Some(hash)=optional(&r,"shared_schedule_offer_hash")?{
 group.blocked|=optional(&r,"run_id")?.and_then(|s|ctx.courses.get(s)).and_then(schedule::Course::token).as_deref()!=Some(hash);
 }
 }
        }
        Ok(ctx)
    }
    fn summary(&self, r: &PgRow) -> Result<Value> {
        let group = optional(r, "group_id")?
            .map(|key| self.groups.get(key).ok_or(STALE))
            .transpose()?;
        let status = text(r, "status")?;
        let shared = group.is_some()
            || optional(r, "run_id")?
                .and_then(|k| self.courses.get(k))
                .is_some_and(schedule::Course::shared);
        let mut v = json!({"id":text(r,"id")?,"claim_id":text(r,"claim_id")?,"status":status,
        "created_at":instant(text(r,"created_at")?)?,"reason":text(r,"reason")?,
        "original":{"job_id":optional(r,"job_id")?,"title":optional(r,"title")?,"time_zone":optional(r,"time_zone")?},
        "proposed":{"cancel":optional(r,"cancel")?.map(|b|b=="true")},
        "awaiting_coordination":status=="submitted"&&group.is_none()&&flag(r,"requires_coordination")?,
        "shared_schedule_only":shared,"shared_schedule":group.map(Group::view),
        "lecturer_name":if shared&&flag(r,"staff")?{optional(r,"lecturer_name")?}else{None}
        });
        if flag(r, "review")? {
            v["review_mode"] = json!("management");
        }
        Ok(v)
    }
}
pub(super) async fn page(db: &mut PgConnection, p: Page) -> Result<Value> {
    if p.p_after_at.is_some() != p.p_after_id.is_some()
        || (p.p_history.is_none() && p.p_job_id.is_none() && p.p_claim_id.is_none())
    {
        return Err(BAD);
    }
    let at = p
        .p_after_at
        .as_deref()
        .map(|s| s.parse::<Timestamp>().map(utc).map_err(|_| BAD))
        .transpose()?;
    let mut rows=sqlx::query("select v.id::text,claim_id::text,status::text,created_at::text,reason,requires_coordination,group_id::text,review,job_id,title,time_zone,run_id,cancel,staff,lecturer_name
 from private.change_visible v where ($1::boolean is null or (status in ('applied','rejected','withdrawn'))=$1)
 and ($2::text is null or (job_id=$2 and current_job=$2::text::uuid)) and ($3::text is null or claim_id=$3::text::uuid)
 and (not $4 or review) and ($5::text is null or v.created_at<$5::text::timestamptz or (v.created_at=$5::text::timestamptz and v.id>$6::text::uuid))
 order by v.created_at desc,v.id limit 41")
 .bind(p.p_history).bind(p.p_job_id.as_deref().map(id).transpose()?).bind(p.p_claim_id.as_deref().map(id).transpose()?).bind(p.p_company_only).bind(at).bind(p.p_after_id.as_deref().map(id).transpose()?).fetch_all(&mut *db).await?;
    let next = if rows.len() > 40 {
        rows.truncate(40);
        let last = rows.last().ok_or(INVALID)?;
        json!({"at":instant(text(last,"created_at")?)?,"id":text(last,"id")?})
    } else {
        Value::Null
    };
    let ctx = Context::load(db, &rows).await?;
    let items = rows
        .iter()
        .map(|r| ctx.summary(r))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"items":items,"next_cursor":next}))
}
