//! A substitution binds a reviewed future block to one recipient. Both
//! lecturers are locked in UUID order before the job and assignment.
use super::{
    super::{
        canonical::canonical,
        exchange::publication::{Dates, Staffing},
        period::{bounded, stamp, utc},
        pricing::{money, quote::Offer},
        records::cents,
    },
    *,
};
use crate::platform_split::Budget;
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};
use sqlx::{Connection, postgres::PgRow};
use std::collections::BTreeSet;
pub(super) mod market;
mod offer;
mod response;
pub(super) use offer::Quote;
pub(super) use response::{Response, respond};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_claim_id: String,
    #[serde(default)]
    p_search: String,
    #[serde(default = "size")]
    p_limit: usize,
}
fn size() -> usize {
    30
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    p_claim_id: String,
    p_target_user_id: String,
    p_request_id: String,
    p_reason: String,
}

fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get(k)?)
}
fn short(first: i64) -> bool {
    first.saturating_sub(Timestamp::now().as_microsecond()) < 168 * 3_600_000_000
}
async fn scope(db: &mut PgConnection, claim: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.release_id',$1,true)")
        .bind(claim)
        .execute(db)
        .await?;
    Ok(())
}
async fn locks(
    db: &mut PgConnection,
    teacher: &str,
    target: &str,
    proposer: &str,
    job: &str,
    claim: &str,
) -> Result<()> {
    sqlx::query("select id from private.handoff_write_people p where id=auth.uid() or id=any($1::text[]::uuid[]) order by p.id for share")
 .bind(vec![teacher,target,proposer]).fetch_all(&mut *db).await?;
    for who in BTreeSet::from([teacher, target]) {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(who)
            .execute(&mut *db)
            .await?;
    }
    sqlx::query("select id from private.handoff_write_jobs where id=$1::text::uuid for update")
        .bind(job)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.handoff_write_claims where id=$1::text::uuid for update")
        .bind(claim)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
struct Source {
    row: PgRow,
    dates: Dates,
    slots: Vec<PgRow>,
}
struct Person {
    row: PgRow,
    contract: Option<String>,
    state: &'static str,
}
impl Source {
    async fn load(db: &mut PgConnection, check_notice: bool) -> Result<Option<Self>> {
        let row=sqlx::query("select id::text,job_id::text,lecturer_id::text,status,currency,rate_unit,amount::text,total_amount::text,terms,terms_version,
 title,customer_name,location,delivery_type,time_zone,job_status,lifecycle_version,requires_contract,company_internal,capacity::int,
 organisation_id::text,own_lecturers_only,archived_at is not null archived,pricing_mode,customer::text,gross_amount::text,gross_total_amount::text,
 gross_currency,platform_percent::text,platform_total_amount::text,regular_percent::text,senior_percent::text,policy_version,
 platform_percent_override::text,platform_share_fixed_total::text,platform_share_per_teaching_day::text,training_components::text,training_creation_preset::text,
 ledger::text,booked_customer::text,booked_currency,booked_rate::text,booked_total::text,booked_percent::text,booked_platform::text,booked_net::text,booked_fee::text,
 invoiced,lecturer_id=auth.uid() as own from private.handoff_source").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if text(&row, "status")? != "confirmed"
            || text(&row, "job_status")? == "archived"
            || flag(&row, "archived")?
            || flag(&row, "invoiced")?
        {
            return Ok(None);
        }
        let slots=sqlx::query("select id::text,starts_at::text,ends_at::text,released_at is not null released,mode,overrides_enabled,override_mode from private.handoff_dates d order by d.starts_at,d.id limit 501").fetch_all(db).await?;
        if slots.len() > 500
            || slots
                .iter()
                .any(|r| !matches!(flag(r, "released"), Ok(false)))
        {
            return Ok(None);
        }
        let Some(dates) = Dates::new(&slots)? else {
            return Ok(None);
        };
        if dates.first <= Timestamp::now().as_microsecond()
            || check_notice && flag(&row, "own")? && short(dates.first)
        {
            return Ok(None);
        }
        Ok(Some(Self { row, dates, slots }))
    }
    async fn people(
        &self,
        db: &mut PgConnection,
        search: &str,
        selected: Option<&[String]>,
    ) -> Result<Vec<Person>> {
        let job = text(&self.row, "job_id")?;
        let mut staffing = Staffing::load(db, job).await?;
        staffing.restrictions(db, job).await?;
        let internal = flag(&self.row, "company_internal")?
            || self
                .row
                .try_get::<Option<bool>, _>("own_lecturers_only")?
                .unwrap_or_default();
        let people = candidates::people(
            db,
            job,
            self.row.try_get("organisation_id")?,
            search,
            selected,
        )
        .await?;
        let mut eligible = vec![];
        let mut ids = Vec::new();
        for r in people {
            let who = text(&r, "id")?;
            if staffing.excluded.contains(who)
                || staffing.confirmed.contains(who)
                || internal && !flag(&r, "member")?
            {
                continue;
            }
            ids.push(who.to_owned());
            eligible.push(r);
        }
        let mut contracts = self.dates.covered(db, &ids).await?;
        let busy = self.dates.busy(db, &ids).await?;
        let mut result = Vec::new();
        for row in eligible {
            let who = text(&row, "id")?;
            let contract = contracts.remove(who);
            let state = if !flag(&row, "exempt")? && (!flag(&row, "cv")? || contract.is_none()) {
                "prerequisite_missing"
            } else if busy.contains(who) {
                "conflict"
            } else {
                "eligible"
            };
            result.push(Person {
                row,
                contract,
                state,
            });
        }
        Ok(result)
    }
}
pub(super) async fn list(db: &mut PgConnection, p: Search) -> Result<Value> {
    if p.p_search.chars().count() > 120
        || p.p_search.contains('\0')
        || !(1..=50).contains(&p.p_limit)
    {
        return Err(BAD);
    }
    scope(db, &id(&p.p_claim_id)?).await?;
    let job = Source::load(db, true).await?.ok_or(BAD)?;
    let mut out = vec![];
    for person in job
        .people(db, &p.p_search, None)
        .await?
        .into_iter()
        .filter(|p| p.state == "eligible")
        .take(p.p_limit)
    {
        out.push(
            json!({"id":text(&person.row,"id")?,"display_name":text(&person.row,"display_name")?}),
        );
    }
    Ok(Value::Array(out))
}
async fn notice(db: &mut PgConnection, key: &str, kind: &str, people: &[&str]) -> Result<()> {
    sqlx::query("insert into private.handoff_write_notices(user_id,kind,resource_id)
 select person,$1,$2::text::uuid from unnest($3::text[]::uuid[]) person
 where not exists(select from private.handoff_write_notices n where n.user_id=person and n.kind=$1 and n.resource_id=$2::text::uuid)")
 .bind(kind).bind(key).bind(people).execute(db).await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.handoff_write_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
 .bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}

pub(super) async fn propose(db: &mut PgConnection, p: Proposal) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let req = id(&p.p_request_id)?;
    let target = id(&p.p_target_user_id)?;
    let reason = p.p_reason.trim();
    if !(5..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('substitute-request:'||auth.uid()::text||$1,0))").bind(&req).execute(&mut *db).await?;
    if let Some(prior)=sqlx::query("select id::text,original_claim_id::text,target_user_id::text,reason from private.handoff_write_offers where proposed_by=auth.uid() and request_id=$1::text::uuid")
 .bind(&req).fetch_optional(&mut *db).await?{
 if text(&prior,"original_claim_id")?!=claim||text(&prior,"target_user_id")?!=target||text(&prior,"reason")?!=reason{return Err(STALE)}
 return Ok(json!(text(&prior,"id")?))
 }
    scope(db, &claim).await?;
    let (teacher, job, actor) = sqlx::query_as::<_, (String, String, String)>(
        "select lecturer_id::text,job_id::text,auth.uid()::text from private.release_target",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if teacher == target {
        return Err(BAD);
    }
    locks(db, &teacher, &target, &actor, &job, &claim).await?;
    let source = Source::load(db, true).await?.ok_or(BAD)?;
    let person = source
        .people(db, "", Some(std::slice::from_ref(&target)))
        .await?
        .pop()
        .filter(|p| p.state == "eligible")
        .ok_or(BAD)?;
    let quote = source.quote(person)?.ok_or(BAD)?;
    let now = Timestamp::now();
    let until = Timestamp::from_microsecond(source.dates.first)
        .map_err(|_| INVALID)?
        .min(
            now.checked_add(SignedDuration::from_hours(168))
                .map_err(|_| INVALID)?,
        );
    if until <= now {
        return Err(STALE);
    }
    sqlx::query("update private.handoff_write_offers set status='expired',resolved_at=$2::text::timestamptz where original_claim_id=$1::text::uuid and status='pending' and expires_at<=$2::text::timestamptz")
 .bind(&claim).bind(utc(now)).execute(&mut *db).await?;
    let hash = format!("{:x}", Sha256::digest(canonical(&quote.terms).as_bytes()));
    let key:String=sqlx::query_scalar("insert into private.handoff_write_new(original_claim_id,job_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,pricing_context,expires_at)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid(),$4::text::uuid,$5,$6::text::jsonb,$7,$8::text::jsonb,$9::text::timestamptz) returning id::text")
 .bind(&claim).bind(job).bind(&target).bind(req).bind(reason).bind(quote.terms.to_string()).bind(hash).bind(quote.context.to_string()).bind(utc(until)).fetch_one(&mut *db).await?;
    notice(db, &key, "substitution_proposed", &[&target]).await?;
    audit(
        db,
        &key,
        "assignment.substitution_proposed",
        json!({"claim_id":claim}),
    )
    .await?;
    Ok(Value::String(key))
}
