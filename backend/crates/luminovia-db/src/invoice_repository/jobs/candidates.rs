//! Candidate selection works on one consistent snapshot. Load the contract chain
//! and schedule for groups of teachers. Neither their calendars nor their
//! individual compensation settings belong in the returned list.
use super::{
    super::{
        MAX_PAYMENTS,
        contracts::Prerequisites,
        exchange::publication::{self, Dates, Staffing},
        period::bounded,
        pricing::{money, quote::Offer},
        scheduled::OrderedSlots,
    },
    *,
};
use jiff::{SignedDuration, Timestamp, civil::Time, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::cmp::Reverse;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobCandidatesSearchInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_job_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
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
    crate::invoice_repository::jobs::access_dao::publication(db, key)
        .await?
        .ok_or(DENIED)
}

pub(super) async fn people(
    db: &mut PgConnection,
    key: &str,
    org: Option<&str>,
    search: &str,
    selected: Option<&[String]>,
) -> Result<Vec<PgRow>> {
    let search = crate::invoice_repository::text_case::Case::term(db, search).await?;
    bounded(
        crate::invoice_repository::jobs::access_dao::people(
            db,
            key,
            org,
            search,
            selected,
            LIMIT as u64,
        )
        .await?,
    )
}

pub(super) async fn validate(
    db: &mut PgConnection,
    key: &str,
    ids: &[String],
) -> Result<OrderedSlots> {
    let slots = publication::schedule(db, key).await?;
    let result = search(
        db,
        Search {
            p_job_id: key.into(),
            p_search: String::new(),
        },
        Purpose::Invite,
        Some((ids, &slots)),
    )
    .await?;
    if result.as_array().is_none_or(|v| v.len() != ids.len()) {
        return Err(BAD);
    }
    Ok(slots)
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
    selection: Option<(&[String], &OrderedSlots)>,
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
        crate::invoice_repository::row_dao::release_target_on_id_by_job_id(&key)
            .optional(&mut *db)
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
    let loaded;
    let (selected, schedule) = match selection {
        Some((ids, slots)) => (Some(ids), slots),
        None => {
            loaded = publication::schedule(db, &key).await?;
            (None, &loaded)
        }
    };
    let OrderedSlots { rows: slots, times } = schedule;
    let dates = Dates::new(times);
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
            || crate::invoice_repository::vacancies::before_deadline(
                field(&job, "claim_deadline")?,
                now,
            )?);
    if !open && (invitation || reopen) {
        return Ok(json!([]));
    }
    let offer = dates
        .as_ref()
        .map(|_| Offer::from_times(&job, slots, times))
        .transpose()?;
    let selection = if draft && !reopen {
        Default::default()
    } else {
        crate::invoice_repository::audience::Audience::at(
            field(&job, "audience_state")?,
            field(&job, "audience")?,
            field(&job, "selection_ends_at")?,
            now,
        )?
    };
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
                || !selection.allows(person.try_get("invited")?)
            {
                "not_eligible"
            } else if busy.contains(&id) {
                "conflict"
            } else if quote.is_none() {
                "quote_unavailable"
            } else if !Prerequisites::person(person)?.satisfied(contracts.contains_key(&id)) {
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
                    results.push(((0u8, false, Reverse(0)), Value::String(id)));
                }
                continue;
            }
            let name: &str = person.try_get("display_name")?;
            if invitation {
                if eligible {
                    results.push(((0u8, false, Reverse(0)), json!({"id":id,"name":name})))
                }
                if results.len() == 40 {
                    break;
                }
                continue;
            }
            let tags = if eligible {
                reasons(&job, person, times, &mut zones)?
            } else {
                vec![]
            };
            let fee = if let Some(q) = quote.filter(|_| show_fee) {
                json!({"amount":money(q.rate.into())?,"total_amount":money(q.total.into())?,"currency":field(&job,"currency")?,"rate_unit":field(&job,"rate_unit")?})
            } else {
                Value::Null
            };
            if replacement {
                results.push(((0u8,false,Reverse(0)),json!({"id":id,"name":name,"eligibility":eligibility,"terms_version":terms(&job,person)?,"quote":fee})));
                continue;
            }
            let rank = match eligibility {
                "eligible" => 0u8,
                "exception_available" => 1,
                "conflict" => 2,
                "quote_unavailable" => 3,
                "not_eligible" => 4,
                _ => 5,
            };
            results.push((
                (rank, !tags.contains(&"subject"), Reverse(tags.len())),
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
