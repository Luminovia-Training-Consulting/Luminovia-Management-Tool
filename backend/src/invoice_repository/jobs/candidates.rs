//! Candidate selection works on one consistent snapshot. Load the contract chain
//! and schedule for groups of teachers. Neither their calendars nor their
//! individual compensation settings belong in the returned list.
use super::{
    super::{
        MAX_PAYMENTS,
        exchange::publication::{Dates, Staffing},
        period::{bounded, stamp},
        pricing::{money, quote::Offer},
    },
    *,
};
use jiff::{SignedDuration, Timestamp, civil::Time, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::cmp::Reverse;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_job_id: String,
    #[serde(default)]
    p_search: String,
}
pub(super) async fn manual(db: &mut PgConnection, p: Search) -> Result<Value> {
    search(db, p, Purpose::Manual, None).await
}
pub(super) async fn audience(db: &mut PgConnection, p: Search) -> Result<Value> {
    search(db, p, Purpose::Invite, None).await
}

fn field<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>> {
    Ok(row.try_get(name)?)
}
pub(super) fn terms(job: &PgRow, person: &PgRow) -> Result<i32> {
    let base: i32 = job.try_get("terms_version")?;
    if field(job, "pricing_mode")? != Some("role_split") {
        return Ok(base);
    }
    role_version(base, person)
}
pub(super) fn role_version(base: i32, person: &PgRow) -> Result<i32> {
    let revision = person
        .try_get::<Option<i32>, _>("compensation_version")?
        .unwrap_or(1);
    if !(1..=99999).contains(&base) || !(1..=1999).contains(&revision) {
        return Err(BAD);
    }
    Ok(revision * 1_000_000 + base * 10 + if person.try_get("senior")? { 2 } else { 1 })
}

fn reasons(
    job: &PgRow,
    p: &PgRow,
    times: &[(Timestamp, Timestamp)],
    zones: &mut std::collections::HashMap<String, TimeZone>,
) -> Result<Vec<&'static str>> {
    let mut tags = Vec::new();
    if p.try_get("subject")? {
        tags.push("subject")
    }
    let formats = p
        .try_get::<Option<Vec<String>>, _>("delivery_formats")?
        .unwrap_or_default();
    let delivery: &str = job.try_get("delivery_type")?;
    if formats.iter().any(|f| f == delivery) {
        tags.push("format")
    }
    let days = p
        .try_get::<Option<Vec<i16>>, _>("teaching_days")?
        .unwrap_or_default();
    let parse = |s: &str| s.parse::<Time>().map_err(|_| INVALID);
    let hours = field(p, "teaching_start")?
        .zip(field(p, "teaching_end")?)
        .map(|(a, b)| Ok::<_, ReadError>((parse(a)?, parse(b)?)))
        .transpose()?;
    let mut weekdays = !days.is_empty();
    let mut fits_hours = hours.is_some();
    if weekdays || fits_hours {
        let name: &str = p.try_get("time_zone")?;
        let zone = match zones.get(name) {
            Some(zone) => zone,
            None => zones
                .entry(name.to_owned())
                .or_insert(TimeZone::get(name).map_err(|_| INVALID)?),
        };
        for &(a, b) in times {
            let start = zone.to_datetime(a);
            if weekdays {
                let last = zone.to_datetime(
                    b.checked_sub(SignedDuration::from_micros(1))
                        .map_err(|_| INVALID)?,
                );
                weekdays = days
                    .contains(&(i16::from(start.date().weekday().to_monday_zero_offset()) + 1))
                    && start.date() == last.date();
            }
            if let Some((from, to)) = hours {
                let end = zone.to_datetime(b);
                fits_hours &=
                    start.date() == end.date() && start.time() >= from && end.time() <= to;
            }
            if !fits_hours && !weekdays {
                break;
            }
        }
    }
    if weekdays {
        tags.push("weekdays")
    }
    if fits_hours {
        tags.push("hours")
    }
    if job.try_get::<bool, _>("urgent")?
        && p.try_get::<Option<bool>, _>("urgent_cover")? == Some(true)
    {
        tags.push("urgent")
    }
    Ok(tags)
}

async fn job(db: &mut PgConnection, key: &str) -> Result<PgRow> {
    Ok(sqlx::query("select status::text,created_by::text,terms_version,course_run_id::text,company_internal,own_lecturers_only,organisation_id::text,capacity::int,
 archived_at is not null as archived,claim_deadline::text,urgent_reopened_at is not null as urgent,
 audience_state,audience,selection_ends_at::text,time_zone,rate_unit,delivery_type,amount::text,total_amount::text,currency,pricing_mode,
 gross_amount::text,gross_total_amount::text,regular_percent::text,senior_percent::text,platform_percent_override::text,
 platform_share_fixed_total::text,platform_share_per_teaching_day::text,training_components::text,
 exists(select from private.reader_grants where permission='finance.gross.read') as gross
 from private.publication_jobs where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?)
}

pub(super) async fn people(
    db: &mut PgConnection,
    key: &str,
    org: Option<&str>,
    search: &str,
    selected: Option<&[String]>,
) -> Result<Vec<PgRow>> {
    let search = crate::invoice_repository::text_case::Case::term(db, search).await?;
    bounded(sqlx::query("select p.id::text,p.display_name,p.time_zone,p.senior,p.mode,p.percent::text,p.daily_rate::text,p.currency,p.cv,p.exempt,p.compensation_version,
 p.delivery_formats,p.teaching_days,p.teaching_start::text,p.teaching_end::text,p.urgent_cover,
 exists(select from private.publication_roster r where r.lecturer_id=p.id and r.organisation_id=$1::text::uuid) member,
 exists(select from private.publication_invited i where i.lecturer_id=p.id and i.job_id=$2::text::uuid) invited,
 exists(select from private.publication_subjects s where s.job_id=$2::text::uuid and s.user_id=p.id) subject
 from private.publication_people p where strpos(lower(p.display_name),$3)>0 and ($5::text[] is null or p.id=any($5::text[]::uuid[])) order by p.display_name,p.id limit $4")
 .bind(org).bind(key).bind(search).bind(LIMIT).bind(selected).fetch_all(db).await?)
}

pub(super) async fn validate(db: &mut PgConnection, key: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let result = search(
        db,
        Search {
            p_job_id: key.into(),
            p_search: String::new(),
        },
        Purpose::Invite,
        Some(ids),
    )
    .await?;
    if result.as_array().is_none_or(|v| v.len() != ids.len()) {
        return Err(BAD);
    }
    Ok(())
}
enum Purpose {
    Manual,
    Invite,
    Reopen,
    Replacement(String),
}
pub(super) async fn reopen(db: &mut PgConnection, key: &str) -> Result<Vec<String>> {
    let list = search(
        db,
        Search {
            p_job_id: key.into(),
            p_search: String::new(),
        },
        Purpose::Reopen,
        None,
    )
    .await?;
    list.as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or(INVALID))
        .collect()
}
pub(super) async fn replacements(
    db: &mut PgConnection,
    key: String,
    person: String,
    query: String,
) -> Result<Value> {
    search(
        db,
        Search {
            p_job_id: key,
            p_search: query,
        },
        Purpose::Replacement(person),
        None,
    )
    .await
}
async fn search(
    db: &mut PgConnection,
    p: Search,
    purpose: Purpose,
    selected: Option<&[String]>,
) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let reopen = matches!(purpose, Purpose::Reopen);
    let invitation = matches!(purpose, Purpose::Invite);
    let source = match &purpose {
        Purpose::Replacement(id) => Some(id),
        _ => None,
    };
    let replacement = source.is_some();
    if reopen {
        sqlx::query("select id from private.release_target where job_id=$1::text::uuid")
            .bind(&key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else {
        authorize(db, Scope::Manager, false).await?;
    }
    if p.p_search.chars().count() > if invitation { 120 } else { 200 } || p.p_search.contains('\0')
    {
        return Err(BAD);
    }
    let job = job(db, &key).await?;
    let draft = field(&job, "status")? == Some("draft");
    if invitation && !draft {
        return Err(DENIED);
    }
    let now = Timestamp::now();
    let slots = bounded(
        sqlx::query(
            "select id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode
 from private.publication_slots where job_id=$1::text::uuid order by starts_at,id limit $2",
        )
        .bind(&key)
        .bind(LIMIT)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let dates = Dates::new(&slots)?;
    let times = slots
        .iter()
        .map(|r| {
            Ok((
                stamp(r.try_get("starts_at")?)?,
                stamp(r.try_get("ends_at")?)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut staff = Staffing::load(db, &key).await?;
    let internal = job.try_get::<bool, _>("company_internal")?;
    let company = internal || job.try_get::<Option<bool>, _>("own_lecturers_only")? == Some(true);
    let show_fee = !internal && job.try_get::<bool, _>("gross")?;
    let open = (replacement
        || reopen
        || !draft && field(&job, "status")? == Some("published")
        || draft && (invitation || field(&job, "course_run_id")?.is_some()))
        && !job.try_get::<bool, _>("archived")?
        && (replacement || staff.positions < job.try_get::<i32, _>("capacity")? as usize)
        && dates
            .as_ref()
            .is_some_and(|d| d.first > now.as_microsecond())
        && (replacement
            || field(&job, "claim_deadline")?
                .map(stamp)
                .transpose()?
                .is_none_or(|t| t > now));
    if !open && (invitation || reopen) {
        return Ok(json!([]));
    }
    let offer = dates
        .as_ref()
        .map(|_| Offer::new(&job, &slots))
        .transpose()?;
    let priority = field(&job, "selection_ends_at")?
        .map(stamp)
        .transpose()?
        .is_some_and(|t| t > now);
    let selection = (!draft || reopen)
        && matches!(field(&job, "audience_state")?, Some("active" | "expired"))
        && (field(&job, "audience")? == Some("selected")
            || priority && field(&job, "audience")? == Some("priority"));
    staff.restrictions(db, &key).await?;
    let people = people(
        db,
        &key,
        field(&job, "organisation_id")?,
        &p.p_search,
        selected,
    )
    .await?;
    let qualified = if replacement {
        release::handover::allowed(db, &key, now).await?
    } else {
        None
    };
    let mut results = Vec::new();
    // Candidate batches commonly share a time zone. Cache its parsed form so
    // schedule checks do not repeatedly parse the same locale identifier.
    let mut zones = std::collections::HashMap::<String, TimeZone>::new();
    for group in people.chunks(256) {
        let ids = group
            .iter()
            .map(|r| r.try_get::<String, _>("id"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let (contracts, busy) = if let Some(d) = dates.as_ref().filter(|_| open) {
            (d.covered(db, &ids).await?, d.busy(db, &ids).await?)
        } else {
            Default::default()
        };
        for (person, id) in group.iter().zip(ids) {
            if source == Some(&id) {
                continue;
            }
            let quote = offer
                .as_ref()
                .map(|o| o.for_teacher(person))
                .transpose()?
                .flatten();
            let eligibility = if !open || staff.confirmed.contains(&id) {
                "unavailable"
            } else if qualified.as_ref().is_some_and(|q| !q.contains(&id))
                || staff.excluded.contains(&id)
                || company && !person.try_get::<bool, _>("member")?
                || selection && (!priority || !person.try_get::<bool, _>("invited")?)
            {
                "not_eligible"
            } else if busy.contains(&id) {
                "conflict"
            } else if quote.is_none() {
                "quote_unavailable"
            } else if !person.try_get::<bool, _>("exempt")?
                && (!person.try_get::<bool, _>("cv")? || !contracts.contains_key(&id))
            {
                if replacement {
                    "prerequisite_missing"
                } else {
                    "exception_available"
                }
            } else {
                "eligible"
            };
            let eligible = eligibility == "eligible";
            if reopen {
                if eligible && field(&job, "created_by")? != Some(id.as_str()) {
                    results.push(((false, false, Reverse(0)), Value::String(id)));
                }
                continue;
            }
            let name: &str = person.try_get("display_name")?;
            if invitation {
                if eligible {
                    results.push(((false, false, Reverse(0)), json!({"id":id,"name":name})))
                }
                if results.len() == 40 {
                    break;
                }
                continue;
            }
            let tags = if eligible {
                reasons(&job, person, &times, &mut zones)?
            } else {
                vec![]
            };
            let fee = if let Some(q) = quote.filter(|_| show_fee) {
                json!({"amount":money(q.rate.into())?,"total_amount":money(q.total.into())?,"currency":field(&job,"currency")?,"rate_unit":field(&job,"rate_unit")?})
            } else {
                Value::Null
            };
            if replacement {
                results.push(((false,false,Reverse(0)),json!({"id":id,"name":name,"eligibility":eligibility,"terms_version":terms(&job,person)?,"quote":fee})));
                continue;
            }
            results.push((
                (!eligible, !tags.contains(&"subject"), Reverse(tags.len())),
                json!({"id":id,"name":name,"eligibility":eligibility,
 "terms_version":terms(&job,person)?,"quote":fee,"match_reasons":tags}),
            ));
        }
        if invitation && results.len() == 40 {
            break;
        }
    }
    results.sort_by_key(|(key, _)| *key);
    Ok(Value::Array(
        results
            .into_iter()
            .take(if reopen { MAX_PAYMENTS } else { 50 })
            .map(|(_, v)| v)
            .collect(),
    ))
}
