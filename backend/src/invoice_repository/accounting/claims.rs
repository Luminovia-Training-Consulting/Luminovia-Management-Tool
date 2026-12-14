//! Check staffing replacements before admitting claims to a page. Continue
//! scanning through rejected rows so a page never implies a false end.
use super::*;
use crate::invoice_repository::period::stamp;
use jiff::Timestamp;
use std::collections::BTreeSet;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    #[serde(default)]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
}
const CANDIDATES:&str="select claim_id::text,job_id::text,title,organisation_id::text,organisation_name,currency,gross_total_amount::text,accepted_at::text,capacity from private.register_candidates c
 where ($1::text is null or (accepted_at,claim_id)<($1::text::timestamptz,$2::text::uuid))
 and (title ilike $3 escape '!' or organisation_name ilike $3 escape '!') order by c.accepted_at desc,c.claim_id desc limit 200";
#[derive(Default)]
struct Released {
    gross: BTreeMap<String, i128>,
    conflicts: BTreeSet<String>,
}
struct Assignment {
    id: String,
    at: Timestamp,
    cancelled: bool,
    billed: bool,
}
#[derive(Default)]
struct Slots {
    latest: Option<Timestamp>,
    retained: bool,
}
impl Released {
    async fn load(db: &mut PgConnection, rows: &[PgRow]) -> Result<Self> {
        let mut result = Self::default();
        let mut ids = Vec::new();
        let mut jobs = BTreeSet::new();
        for r in rows {
            ids.push(r.try_get::<&str, _>(0)?);
            if r.try_get::<i32, _>(8)? == 1 {
                jobs.insert(r.try_get::<&str, _>(1)?);
            }
        }
        for row in bounded(sqlx::query("select source_claim_id::text,released_gross::text from private.register_released where source_claim_id=any($1::text[]::uuid[]) and released_gross is not null limit $2").bind(&ids).bind(LIMIT).fetch_all(&mut *db).await?)?{
    *result.gross.entry(row.try_get(0)?).or_default()+=i128::from(cents(row.try_get(1)?)?);
  }
        if jobs.is_empty() {
            return Ok(result);
        }
        let mut by_job = BTreeMap::<String, Vec<Assignment>>::new();
        let mut cancelled = vec![];
        let candidates: BTreeSet<_> = ids.into_iter().collect();
        let staffing =
            "select claim_id::text,job_id::text,accepted_at::text,status::text,billed::text
            from private.register_staffing where job_id=any($1::text[]::uuid[]) limit $2";
        for r in bounded(
            sqlx::query(staffing)
                .bind(jobs.into_iter().collect::<Vec<_>>())
                .bind(LIMIT)
                .fetch_all(&mut *db)
                .await?,
        )? {
            let id: String = r.try_get(0)?;
            let billed = r.try_get::<Option<&str>, _>(4)?.is_some();
            if !billed && !candidates.contains(id.as_str()) {
                continue;
            }
            let assignment = Assignment {
                id,
                at: stamp(r.try_get(2)?)?,
                cancelled: r.try_get::<&str, _>(3)? == "cancelled",
                billed,
            };
            if assignment.cancelled {
                cancelled.push(assignment.id.clone());
            }
            by_job.entry(r.try_get(1)?).or_default().push(assignment);
        }
        if cancelled.is_empty() {
            return Ok(result);
        }
        let mut slots = BTreeMap::<String, Slots>::new();
        for r in bounded(sqlx::query("select claim_id::text,starts_at::text,released_at::text from private.register_staffing_sessions where claim_id=any($1::text[]::uuid[]) limit $2")
   .bind(cancelled).bind(LIMIT).fetch_all(db).await?)?{
    let s=slots.entry(r.try_get(0)?).or_default();
    let start=stamp(r.try_get(1)?)?;
    let release=r.try_get::<Option<&str>,_>(2)?.map(stamp).transpose()?;
    if release.is_none_or(|t|t>=start){s.retained=true;}
    s.latest=s.latest.max(release);
  }
        let released = |a: &Assignment| -> Option<Timestamp> {
            if !a.cancelled {
                return None;
            }
            let sessions = slots.get(&a.id)?;
            if sessions.retained {
                return None;
            }
            sessions.latest
        };
        for job in by_job.values() {
            // No candidate is already billed. There are only two ways to
            // collide with a billed assignment on a single-seat job:
            // a later billed replacement, or an earlier released bill.
            // Equal acceptance timestamps put the billed assignment first.
            let latest = job.iter().filter(|a| a.billed).map(|a| a.at).max();
            let Some(latest) = latest else {
                continue;
            };
            let earliest = job
                .iter()
                .filter(|a| a.billed)
                .filter_map(|a| released(a).map(|at| a.at.max(at)))
                .min();
            for candidate in job.iter().filter(|a| !a.billed) {
                if earliest.is_some_and(|cutoff| cutoff <= candidate.at)
                    || (candidate.at < latest && released(candidate).is_some_and(|at| at <= latest))
                {
                    result.conflicts.insert(candidate.id.clone());
                }
            }
        }
        Ok(result)
    }
}
pub(super) async fn read(db: &mut PgConnection, p: Input) -> Result<Value> {
    if !Source::Customer.bind(db).await? {
        return Err(DENIED);
    }
    let mut cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 80)?;
    let filter = pattern(&p.p_search)?;
    let mut items = vec![];
    let mut seen = 0;
    loop {
        let rows = sqlx::query(CANDIDATES)
            .bind(&cursor.at)
            .bind(&cursor.key)
            .bind(&filter)
            .fetch_all(&mut *db)
            .await?;
        seen += rows.len();
        if seen > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        if rows.is_empty() {
            break;
        }
        let excluded = Released::load(db, &rows).await?;
        for row in &rows {
            let text = |i: usize| row.try_get::<&str, _>(i);
            let key = text(0)?;
            cursor.at = Some(instant(text(7)?)?);
            cursor.key = Some(key.to_owned());
            let gross = i128::from(cents(text(6)?)?);
            if excluded.conflicts.contains(key)
                || excluded.gross.get(key).is_some_and(|n| *n >= gross)
            {
                continue;
            }
            if items.len() == cursor.limit as usize {
                return Ok(json!({"items":items,"has_more":true}));
            }
            items.push(json!({"claim_id":key,"job_id":text(1)?,"title":text(2)?,"organisation_id":text(3)?,"organisation_name":text(4)?,
    "currency":text(5)?,"accepted_charge":fixed(gross)?,"accepted_at":cursor.at}));
        }
        if rows.len() < 200 {
            break;
        }
    }
    Ok(json!({"items":items,"has_more":false}))
}
