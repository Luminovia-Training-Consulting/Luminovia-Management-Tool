//! Both reads and edits resolve the same effective assignment and disclosure
//! policy. Do not copy the job's placeholder zero into a private price.
use super::{
    super::{
        period::{bounded, stamp},
        pricing::money,
        records::cents,
    },
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
const DAILY: &str = "platform_share_per_teaching_day";
fn text<'a>(r: &'a PgRow, field: &str) -> Result<&'a str> {
    Ok(r.try_get(field)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn cash(r: &PgRow, key: &str) -> Result<Value> {
    r.try_get::<Option<&str>, _>(key)?
        .map(|s| money(cents(s)?.into()))
        .transpose()
        .map(Option::unwrap_or_default)
}
struct Snapshot {
    job: PgRow,
    claims: Vec<PgRow>,
    first_start: Option<Timestamp>,
    sessions: Vec<PgRow>,
    topics: Vec<String>,
}
impl Snapshot {
    async fn load(db: &mut PgConnection, key: &str) -> Result<Self> {
        sqlx::query("select set_config('luminovia.edit_job',$1,true)")
            .bind(key)
            .execute(&mut *db)
            .await?;
        let job=sqlx::query("select id::text,course_run_id::text,status,title,description,time_zone,delivery_type,location,lifecycle_version,terms_version,terms,requires_contract,claim_deadline::text,capacity::int,company_internal,owned,
 amount::text,total_amount::text,currency,rate_unit,gross,finance,management,price_own,commissioned,gross_amount::text,gross_total_amount::text,platform_percent_override::text,platform_share_per_teaching_day::text,structured,sibling,history
 from private.correction_source").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let claims = amendments::selected_terms(db, amendments::TermsFor::Correction).await?;
        let first_start = if let [claim] = claims.as_slice() {
            let id = text(claim, "id")?;
            super::super::period::claim_starts(
                db,
                sqlx::query(amendments::CORRECTION_STARTS).bind(id),
            )
            .await?
            .remove(id)
        } else {
            None
        };
        let sessions=bounded(sqlx::query("select id::text,starts_at::text,ends_at::text,course_session_id::text from private.correction_sessions s order by s.starts_at,s.id limit 50001").fetch_all(&mut *db).await?)?;
        let topics=bounded(sqlx::query_scalar("select topic_id::text from private.correction_topics order by topic_id limit 50001").fetch_all(db).await?)?;
        Ok(Self {
            job,
            claims,
            first_start,
            sessions,
            topics,
        })
    }
    fn scoped(&self) -> Result<bool> {
        let j = &self.job;
        let [c] = self.claims.as_slice() else {
            return Ok(false);
        };
        Ok(flag(j, "management")?
            && flag(j, "finance")?
            && flag(c, "ledger")?
            && !flag(c, "own")?
            && text(j, "status")? != "archived"
            && j.try_get::<i32, _>("capacity")? == 1
            && !flag(j, "company_internal")?
            && !flag(j, "sibling")?
            && self.first_start.is_some_and(|t| t > Timestamp::now())
            && !flag(c, "invoiced")?
            && !flag(c, "under_review")?
            && !flag(c, "billed")?
            && !flag(c, "reserved")?)
    }
    fn daily(&self) -> Result<bool> {
        let j = &self.job;
        Ok(!flag(j, "company_internal")?
            && flag(j, "commissioned")?
            && (flag(j, "gross")?
                || flag(j, "price_own")?
                    && flag(j, "owned")?
                    && (j
                        .try_get::<Option<&str>, _>("platform_percent_override")?
                        .is_some()
                        || j.try_get::<Option<&str>, _>(DAILY)?.is_some())))
    }
    fn view(&self) -> Result<Value> {
        let j = &self.job;
        let claim = self.claims.first();
        let gross = flag(j, "gross")?;
        let cap = !gross && self.scoped()?;
        let internal = flag(j, "company_internal")?;
        let commission = flag(j, "commissioned")?;
        let history = flag(j, "history")?;
        let net = if let Some(c) = claim {
            if flag(c, "ledger")? {
                gross || cap
            } else {
                flag(j, "finance")?
            }
        } else {
            flag(j, "finance")?
        };
        let mut sessions = Vec::new();
        for r in &self.sessions {
            sessions.push(json!({"starts_at":instant(text(r,"starts_at")?)?,"ends_at":instant(text(r,"ends_at")?)?}));
        }
        let mut fields = json!({"sessions":sessions,"topic_ids":self.topics,"requires_contract":flag(j,"requires_contract")?,
 "claim_deadline":j.try_get::<Option<&str>,_>("claim_deadline")?.map(instant).transpose()?,
 "amount":null,"total_amount":null,"gross_amount":null,"gross_total_amount":null});
        for key in [
            "title",
            "description",
            "location",
            "time_zone",
            "delivery_type",
            "status",
            "terms",
            "currency",
            "rate_unit",
        ] {
            fields[key] = json!(text(j, key)?)
        }
        if net && let Some(c) = claim {
            let current = c
                .try_get::<Option<&str>, _>("accepted")?
                .map(serde_json::from_str::<Value>)
                .transpose()
                .map_err(|_| INVALID)?;
            for field in ["rate_unit", "terms", "amount", "total_amount"] {
                fields[field] = if let Some(v) = &current {
                    v[field].clone()
                } else if matches!(field, "amount" | "total_amount") {
                    cash(c, field)?
                } else {
                    json!(text(c, field)?)
                };
            }
        } else if net && !commission && !internal {
            fields["amount"] = cash(j, "amount")?;
            fields["total_amount"] = cash(j, "total_amount")?;
        }
        let source = claim.unwrap_or(j);
        if gross {
            fields["gross_amount"] = cash(source, "gross_amount")?;
            fields["gross_total_amount"] = cash(source, "gross_total_amount")?;
        }
        if matches!(text(j, "status")?, "draft" | "published") && !history && self.daily()? {
            fields[DAILY] = cash(j, DAILY)?;
        }
        let limit = if cap {
            json!({"amount":cash(source,"gross_amount")?,"total_amount":cash(source,"gross_total_amount")?,"currency":text(j,"currency")?})
        } else {
            Value::Null
        };
        Ok(
            json!({"job_id":text(j,"id")?,"version":j.try_get::<i32,_>("lifecycle_version")?,
 "assignment_id":claim.map(|c|text(c,"id")).transpose()?,"can_edit_compensation":net&&!internal&&(claim.is_some()||!commission&&!history),
 "compensation_cap":limit,"can_edit_gross":gross&&commission&&!history,"fields":fields}),
        )
    }
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    Snapshot::load(db, &id(&p.p_job_id)?).await?.view()
}

use super::super::{
    canonical::canonical, contracts::coverage, exchange::schedule, links::secure_url, period::utc,
    pricing, training::receipts::fingerprint,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
mod accepted;
mod calendar;
mod pending;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_job_id: String,
    p_expected_version: i32,
    p_request_id: String,
    p_payload: Value,
    p_reason: Option<String>,
}
type Patch = serde_json::Map<String, Value>;
const FINANCIAL: [&str; 5] = [
    "amount",
    "total_amount",
    "gross_amount",
    "gross_total_amount",
    DAILY,
];
fn integer(v: &Value) -> Result<i64> {
    let n = crate::dashboard::cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(0..=999_999_999_999).contains(&n) {
        return Err(BAD);
    }
    Ok(n)
}
fn patch(input: &Value, snapshot: &Value) -> Result<Patch> {
    let previous = &snapshot["fields"];
    let mut delta = Patch::new();
    for (k, v) in input.as_object().ok_or(BAD)? {
        let valid = match k.as_str() {
            "title" | "description" | "location" | "delivery_type" | "time_zone" | "status"
            | "terms" | "rate_unit" | "currency" => v.as_str().is_some_and(|s| !s.contains('\0')),
            "sessions" | "topic_ids" => v.is_array(),
            "requires_contract" => v.is_boolean(),
            "claim_deadline" => v.is_null() || publish::when(v.as_str())?.is_some(),
            key if FINANCIAL.contains(&key) => v.is_null() || v.is_number(),
            _ => false,
        };
        if !valid {
            return Err(BAD);
        }
        if previous.get(k) == Some(v) {
            continue;
        }
        if FINANCIAL.contains(&k.as_str()) {
            let n = integer(v)?;
            if previous[k].is_number() && integer(&previous[k])? == n {
                continue;
            }
        }
        if k == "claim_deadline"
            && publish::when(v.as_str())?.is_some_and(|d| d <= Timestamp::now())
        {
            return Err(BAD);
        }
        if k == "status" && !matches!(v.as_str(), Some("draft" | "published" | "archived")) {
            return Err(BAD);
        }
        delta.insert(k.clone(), v.clone());
    }
    if input.get("rate_unit").unwrap_or(&previous["rate_unit"]) == "fixed_total" {
        for (a, b) in [
            ("amount", "total_amount"),
            ("gross_amount", "gross_total_amount"),
        ] {
            for (from, to) in [(a, b), (b, a)] {
                if delta.contains_key(from) && input.get(to).is_none() {
                    delta.insert(to.into(), input[from].clone());
                }
            }
        }
    }
    Ok(delta)
}
async fn audit(db: &mut PgConnection, key: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::CORRECT_AUDIT)
        .bind(action)
        .bind(key)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn first_correct_claim(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "select id::text,lecturer_id::text from private.correct_claims",
    )
    .fetch_all(&mut *db)
    .await?;
    Ok(rows.into_iter().min_by(|a, b| a.0.cmp(&b.0)))
}
async fn lock(db: &mut PgConnection, key: &str, version: i32) -> Result<Snapshot> {
    let pending = first_correct_claim(db).await?;
    if let Some((_, who)) = &pending {
        sqlx::query(
            "select id from private.correct_people where id=$1::text::uuid and active for share",
        )
        .bind(who)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        for scope in [who.clone(), format!("invoice:{who}")] {
            sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(scope)
                .execute(&mut *db)
                .await?;
        }
        sqlx::query("select topic_id from private.correct_topics order by topic_id for share")
            .fetch_all(&mut *db)
            .await?;
    }
    let actual: i32 =
        sqlx::query_scalar("select lifecycle_version from private.correct_jobs for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if actual != version {
        return Err(STALE);
    }
    let current = first_correct_claim(db).await?;
    if let Some((id, lecturer)) = &current {
        let locked = sqlx::query_scalar::<_, String>(
            "select lecturer_id::text from private.correct_claims where id=$1::text::uuid for update",
        )
        .bind(id)
        .fetch_optional(&mut *db)
        .await?;
        if locked.as_deref() != Some(lecturer.as_str()) {
            return Err(STALE);
        }
    }
    if pending != current {
        return Err(STALE);
    }
    if pending.is_some()
        && let Some(run) =
            sqlx::query_scalar::<_, String>("select id::text from private.correct_runs for update")
                .fetch_optional(&mut *db)
                .await?
    {
        for ns in ["course-readiness", "training-delivery"] {
            sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("{ns}:{run}"))
                .execute(&mut *db)
                .await?;
        }
    }
    Snapshot::load(db, key).await
}
pub(super) async fn write(db: &mut PgConnection, p: Edit) -> Result<Value> {
    let job = id(&p.p_job_id)?;
    let req = id(&p.p_request_id)?;
    let reason = p
        .p_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Updated through the staff record editor");
    if reason.contains('\0')
        || !(5..=2000).contains(&reason.chars().count())
        || p.p_expected_version < 1
        || !p.p_payload.is_object()
    {
        return Err(BAD);
    }
    let digest = Sha256::digest(
        canonical(&json!([job, p.p_expected_version, p.p_payload, reason])).as_bytes(),
    )
    .to_vec();
    sqlx::query("select set_config('luminovia.edit_job',$1,true),pg_advisory_xact_lock(hashtextextended('staff-job-edit:'||auth.uid()::text||$2,0))")
 .bind(&job).bind(&req).execute(&mut *db).await?;
    authorize(db, Scope::Manager, true).await?;
    if let Some((old,result,scope))=sqlx::query_as::<_,(Vec<u8>,String,Option<String>)>("select request_digest,result::text,money_scope from private.correct_receipts where request_id=$1::text::uuid").bind(&req).fetch_optional(&mut *db).await?{
 let snapshot=Snapshot::load(db,&job).await?;
 if !match scope.as_deref(){None=>true,Some("gross")=>flag(&snapshot.job,"gross")?,Some("net")=>flag(&snapshot.job,"finance")?,Some("daily_platform")=>snapshot.daily()?,_=>false}{return Err(DENIED)}
 if old!=digest{return Err(BAD)}
 return serde_json::from_str(&result).map_err(|_|INVALID)
 }
    let snap = lock(db, &job, p.p_expected_version).await?;
    let view = snap.view()?;
    let mut delta = patch(&p.p_payload, &view)?;
    let keys: BTreeSet<_> = delta.keys().cloned().collect();
    let desired = delta.remove("status");
    let (scope, amendment) = if snap.claims.is_empty() {
        (snap.pending(db, &delta, reason).await?, None)
    } else {
        let j = &snap.job;
        if snap.claims.len() != 1
            || flag(&snap.claims[0], "own")?
            || flag(j, "sibling")?
            || text(j, "status")? == "archived"
            || j.try_get::<i32, _>("capacity")? != 1
            || desired
                .as_ref()
                .is_some_and(|s| s != "published" || view["fields"]["status"] != "draft")
        {
            return Err(BAD);
        }
        if delta.is_empty() {
            (None, None)
        } else {
            let (scope, key) = snap.accepted(db, &delta, reason).await?;
            (scope, Some(key))
        }
    };
    if let Some(state) = desired {
        let mut action = state.as_str().ok_or(BAD)?;
        if action == "published" && snap.claims.is_empty() && flag(&snap.job, "history")? {
            action = "reopen"
        }
        lifecycle::staff_edit(
            db,
            &job,
            action,
            json!({"reason":reason.chars().take(1000).collect::<String>()}),
        )
        .await?;
    }
    let version: i32 = sqlx::query_scalar("select lifecycle_version from private.correct_jobs")
        .fetch_one(&mut *db)
        .await?;
    let receipt = json!({"job_id":job,"version":version,"assignment_id":view["assignment_id"],"amendment_id":amendment});
    sqlx::query("insert into private.correct_receipts(actor_id,request_id,request_digest,result,money_scope) values(auth.uid(),$1::text::uuid,$2,$3::text::jsonb,$4)")
 .bind(req).bind(digest).bind(receipt.to_string()).bind(scope).execute(&mut *db).await?;
    if !keys.is_empty() {
        audit(
            db,
            &job,
            "job.staff_direct_edit",
            json!({"fields":keys,"amendment_id":amendment}),
        )
        .await?;
    }
    Ok(receipt)
}
pub(super) async fn company_edit(
    db: &mut PgConnection,
    job: &str,
    version: i32,
    req: String,
    changes: Value,
    reason: &str,
) -> Result<Value> {
    write(
        db,
        Edit {
            p_job_id: job.to_owned(),
            p_expected_version: version,
            p_request_id: req,
            p_payload: changes,
            p_reason: Some(reason.to_owned()),
        },
    )
    .await
}
