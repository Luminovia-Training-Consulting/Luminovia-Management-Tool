//! A substitution binds a reviewed future block to one recipient. Both
//! lecturers are locked in UUID order before the job and assignment.
use super::{
    super::{
        canonical::canonical,
        contracts::Prerequisites,
        exchange::publication::{Dates, Staffing},
        period::{bounded, stamp, utc},
        pricing::{money, quote::Offer},
        records::cents,
        scheduled::OrderedSlots,
    },
    *,
};
use crate::invoice_repository::jobs::change_activity_dao as changes_dao;
use jiff::{SignedDuration, Timestamp};
use luminovia_domain::platform_split::Budget;
use sha2::{Digest, Sha256};
use sqlx::{Connection, postgres::PgRow};
use std::collections::BTreeSet;
pub(crate) mod market;
mod offer {
    use super::*;
    pub(in crate::invoice_repository::jobs) struct Quote {
        pub terms: Value,
        pub context: Value,
        pub contract: Option<String>,
        pub net: Budget,
        pub detail: Option<Value>,
    }
    fn cash(r: &PgRow, key: &str) -> Result<Option<i64>> {
        r.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
    }
    fn value(n: Option<i64>) -> Result<Option<Value>> {
        n.map(|v| money(v.into())).transpose()
    }
    impl Source {
        pub(super) fn quote(&self, person: Person) -> Result<Option<Quote>> {
            let r = &self.row;
            let model = r
                .try_get::<Option<&str>, _>("pricing_mode")?
                .unwrap_or("uncommissioned");
            let role = model == "role_split";
            let version = candidates::terms(r, &person.row)?;
            let Some((net, detail)) =
                Offer::from_times(r, &self.slots.rows, &self.slots.times)?.resolved(&person.row)?
            else {
                return Ok(None);
            };
            let total = cash(r, "gross_total_amount")?;
            let platform = total
                .map(|n| n.checked_sub(net.total).ok_or(INVALID))
                .transpose()?;
            let percent = if role {
                let Ok(points) = luminovia_domain::platform_split::earned_share(
                    total.ok_or(INVALID)?,
                    platform.ok_or(INVALID)?,
                ) else {
                    return Ok(None);
                };
                Some(money(i128::from(points))?)
            } else {
                value(cash(r, "platform_percent")?)?
            };
            let context = json!({"model":model,"recipient_id":text(&person.row,"id")?,
 "role_discriminator":role.then(||flag(&person.row,"senior")).transpose()?,
 "policy_version":r.try_get::<Option<i32>,_>("policy_version")?,"amount":money(net.rate.into())?,"total_amount":money(net.total.into())?,
 "currency":text(r,"currency")?,"quote_version":version,"organisation_id":r.try_get::<Option<&str>,_>("customer")?,
 "gross_amount":value(cash(r,"gross_amount")?)?,"gross_total_amount":value(total)?,"platform_percent":percent,
 "platform_total_amount":value(platform)?});
            let mut sessions = Vec::new();
            for slot in &self.slots.rows {
                sessions.push(json!({"starts_at":instant(text(slot,"starts_at")?)?,"ends_at":instant(text(slot,"ends_at")?)?}));
            }
            let mut terms = json!({"sessions":sessions,"amount":context["amount"],"total_amount":context["total_amount"],"terms_version":version,"requires_contract":flag(r,"requires_contract")?});
            for field in [
                "title",
                "customer_name",
                "time_zone",
                "delivery_type",
                "location",
                "currency",
                "rate_unit",
                "terms",
            ] {
                terms[field] = json!(text(r, field)?)
            }
            Ok(Some(Quote {
                terms,
                context,
                net,
                detail,
                contract: person.contract,
            }))
        }
        pub(super) fn reconciles(&self, quote: &Quote) -> Result<bool> {
            let r = &self.row;
            if r.try_get::<Option<&str>, _>("ledger")?.is_none() {
                return Ok(true);
            }
            let same = |a: &str, b: &str| -> Result<bool> {
                Ok(r.try_get::<Option<&str>, _>(a)? == r.try_get::<Option<&str>, _>(b)?)
            };
            if !same("customer", "booked_customer")?
                || !same("gross_currency", "booked_currency")?
                || cash(r, "gross_amount")? != cash(r, "booked_rate")?
                || cash(r, "gross_total_amount")? != cash(r, "booked_total")?
            {
                return Ok(false);
            }
            if let Some(detail) = &quote.detail
                && cash(r, "booked_total")? != Some(cents(&detail["customer_total"].to_string())?)
            {
                return Ok(false);
            }
            if quote.context["model"] == "role_split" {
                return Ok(true);
            }
            Ok(cash(r, "platform_percent")? == cash(r, "booked_percent")?
                && cash(r, "platform_total_amount")? == cash(r, "booked_platform")?
                && Some(quote.net.rate) == cash(r, "booked_net")?
                && Some(quote.net.total) == cash(r, "booked_fee")?)
        }
    }
}
mod response;
mod waiting_dao;
mod wire_read_dao;
pub(super) use offer::Quote;
pub(crate) use response::Response;
pub(super) use response::respond;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubstitutionCandidatesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_claim_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default = "size")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<usize>", optional))]
    p_limit: usize,
}
fn size() -> usize {
    30
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ProposeJobSubstitutionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Proposal {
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
    local_context!(db, "release_id" => claim).await?;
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
    wire_read_dao::lock_people(db, teacher, target, proposer).await?;
    for who in BTreeSet::from([teacher, target]) {
        crate::invoice_repository::context_dao::Lock::key(who)
            .acquire(&mut *db)
            .await?;
    }
    crate::invoice_repository::row_dao::handoff_write_jobs(job)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::handoff_write_claims(claim)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
struct Source {
    row: PgRow,
    dates: Dates,
    slots: OrderedSlots,
}
struct Person {
    row: PgRow,
    contract: Option<String>,
    state: &'static str,
}
impl Source {
    async fn load(db: &mut PgConnection, check_notice: bool) -> Result<Option<Self>> {
        let row = wire_read_dao::source(db).await?.ok_or(DENIED)?;
        if text(&row, "status")? != "confirmed"
            || text(&row, "job_status")? == "archived"
            || flag(&row, "archived")?
            || flag(&row, "invoiced")?
        {
            return Ok(None);
        }
        let slots = wire_read_dao::dates(db).await?;
        if slots.len() > 500
            || slots
                .iter()
                .any(|r| !matches!(flag(r, "released"), Ok(false)))
        {
            return Ok(None);
        }
        let slots = OrderedSlots::new(slots)?;
        let Some(dates) = Dates::new(&slots.times) else {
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
            let state = if !Prerequisites::person(&row)?.satisfied(contract.is_some()) {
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
    crate::invoice_repository::notification_create::Notice::Handoff { kind, people }
        .insert(db, key)
        .await?;
    Ok(())
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::HANDOFF_WRITE_AUDIT
        .record(db, action, key, &details)
        .await?;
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
    crate::invoice_repository::context_dao::Lock::actor("substitute-request:", &req)
        .acquire(&mut *db)
        .await?;
    if let Some(prior) = wire_read_dao::prior(db, &req).await? {
        if text(&prior, "original_claim_id")? != claim
            || text(&prior, "target_user_id")? != target
            || text(&prior, "reason")? != reason
        {
            return Err(STALE);
        }
        return Ok(json!(text(&prior, "id")?));
    }
    scope(db, &claim).await?;
    let (teacher, job, actor) = wire_read_dao::target(db).await?.ok_or(DENIED)?;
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
    crate::invoice_repository::jobs::decision_dao::expire(&claim, &utc(now))
        .apply(db)
        .await?;
    let hash =
        luminovia_domain::hex::encode_lower(&Sha256::digest(canonical(&quote.terms).as_bytes()));
    let key = changes_dao::Transfer {
        claim: &claim,
        job: &job,
        target: &target,
        req: &req,
        reason,
        terms: quote.terms.to_string(),
        hash,
        context: quote.context.to_string(),
        until: utc(until),
    }
    .insert()
    .save(db)
    .await?;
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
