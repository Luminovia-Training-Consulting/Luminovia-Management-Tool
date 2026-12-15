use super::*;
use crate::invoice_repository::contracts::{Prerequisites, Versions, current_versions};
use crate::invoice_repository::subject::Profile;
use std::collections::HashSet;

pub(super) enum Mode {
    Dashboard,
    Recommended(Prerequisites),
}

pub(super) async fn recommendations(
    db: &mut PgConnection,
    open: &HashMap<String, Entry>,
    mode: Mode,
) -> Result<HashSet<String>> {
    let mut topics = Vec::new();
    let mut ids = Vec::new();
    for (key, j) in open {
        if matches!(mode, Mode::Dashboard) && j.subjects.is_empty() {
            continue;
        }
        ids.push(key);
        topics.extend(j.subjects.iter().map(|t| (key.clone(), t.id.clone())));
    }
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let profile = Profile::from_topics(db, topics).await?;
    let mut matched = HashSet::new();
    let mut pending = Vec::new();
    let rows = bounded(sqlx::query("select id::text,teaching_language,languages,required,qualifications,evidence,exempt from private.discovery_match where id=any($1::text[]::uuid[]) limit $2")
        .bind(ids).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for row in rows {
        let key: String = row.try_get(0)?;
        let job = open.get(&key).ok_or(INVALID)?;
        let end = job.times.iter().map(|p| p.1).max().ok_or(INVALID)?;
        if !profile.matches(&key, &row, end)? {
            continue;
        }
        if matches!(mode, Mode::Recommended(Prerequisites::CheckContract)) {
            pending.push((key, job.times[0].0.as_microsecond(), end.as_microsecond()));
        } else {
            matched.insert(key);
        }
    }
    if !pending.is_empty() {
        let contracts = current_versions(db).await?;
        let mut versions = Versions::new(&contracts)?;
        for (key, first, last) in pending {
            if versions.covering(first, last)?.is_some() {
                matched.insert(key);
            }
        }
    }
    Ok(matched)
}

// Pick one next date per course before filling additional positions. Then
// render the chosen dates in chronological order with their accepted terms.
async fn assignment_overview(
    db: &mut PgConnection,
    now: Timestamp,
) -> Result<(usize, usize, Vec<Value>)> {
    use crate::identifiers::parse_uuid_bytes;
    const DISPLAY: usize = 5;
    // A confirmed assignment without a future session still counts. Keep
    // fee history and titles out of the scan, including for past assignments.
    let mut assignments = HashSet::new();
    let mut seen = HashMap::<[u8; 16], usize>::new();
    let mut count = 0usize;
    let mut selected = std::collections::BTreeMap::new();
    let mut rows = sqlx::query(
        "select s.id::text,s.starts_at::text,s.ends_at::text,a.id::text,a.job_id::text
        from private.discovery_owned_index a left join private.discovery_owned_slots s
          on s.claim_id=a.id and s.ends_at>$1::text::timestamptz
        order by s.starts_at,s.id limit $2",
    )
    .bind(utc(now))
    .bind(2 * LIMIT - 1)
    .fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        assignments.insert(parse_uuid_bytes(row.try_get(3)?).map_err(|_| INVALID)?);
        if assignments.len() >= LIMIT as usize {
            return Err(ReadError::TooLarge);
        }
        if row.try_get::<Option<&str>, _>(0)?.is_none() {
            continue;
        }
        count += 1;
        if count >= LIMIT as usize {
            return Err(ReadError::TooLarge);
        }
        let job = parse_uuid_bytes(row.try_get(4)?).map_err(|_| INVALID)?;
        let position = seen.entry(job).or_default();
        let rank = (*position, count);
        *position += 1;
        if selected.len() < DISPLAY
            || selected
                .last_key_value()
                .is_some_and(|(worst, _)| rank < *worst)
        {
            selected.insert(rank, row);
            if selected.len() > DISPLAY {
                selected.pop_last();
            }
        }
    }
    drop(rows);
    if selected.is_empty() {
        return Ok((assignments.len(), count, Vec::new()));
    }
    let mut ordered: Vec<_> = selected.into_iter().collect();
    ordered.sort_unstable_by_key(|((_, sequence), _)| *sequence);
    let ids = ordered
        .iter()
        .map(|(_, r)| r.try_get::<&str, _>(3))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut claims = HashMap::<String, PgRow>::new();
    for row in sqlx::query("select id::text,job_id::text,title,company_internal,total_amount::text,currency,revised,revised_currency
        from private.discovery_owned where id=any($1::text[]::uuid[]) limit 6").bind(ids).fetch_all(db).await? {
        if claims.insert(row.try_get(0)?,row).is_some(){return Err(INVALID);}
    }
    let mut items = Vec::with_capacity(ordered.len());
    for (_, row) in ordered {
        let claim = claims.get(row.try_get::<&str, _>(3)?).ok_or(INVALID)?;
        let internal: bool = claim.try_get(3)?;
        let fee = if internal {
            Value::Null
        } else {
            let total = claim
                .try_get::<Option<&str>, _>(6)?
                .unwrap_or(claim.try_get(4)?);
            let currency = claim
                .try_get::<Option<&str>, _>(7)?
                .unwrap_or(claim.try_get(5)?);
            json!({"total_amount":money(cents(total)?.into())?,"currency":currency})
        };
        items.push(json!({"id":row.try_get::<&str,_>(0)?,"starts_at":instant(row.try_get(1)?)?,"ends_at":instant(row.try_get(2)?)?,
 "accepted_fee":fee,"job":{"id":claim.try_get::<&str,_>(1)?,"title":claim.try_get::<&str,_>(2)?,"company_internal":internal}}))
    }
    Ok((assignments.len(), count, items))
}

pub(in crate::invoice_repository::jobs) async fn dashboard(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let actor = Viewer::load(db, false).await?;
    let manager: bool = actor.row.try_get("manager")?;
    let until = actor
        .now
        .checked_add(jiff::SignedDuration::from_hours(14 * 24))
        .map_err(|_| INVALID)?;
    let mut expired = 0;
    let mut upcoming = 0;
    let mut open = HashMap::new();
    for (key, j) in load(db, None, true, false).await? {
        if manager {
            if j.date("claim_deadline")?.is_some_and(|t| t <= actor.now) {
                expired += 1
            }
            if j.times.iter().any(|&(t, _)| t >= actor.now && t < until) {
                upcoming += 1
            }
        }
        if j.open(actor.now)? {
            open.insert(key, j);
        }
    }
    let management = if manager {
        let drafts=bounded(sqlx::query_scalar::<_,String>("select id::text from private.discovery_jobs where manager and status='draft' limit $1").bind(LIMIT).fetch_all(&mut *db).await?)?.len();
        json!({"drafts":drafts,"expired":expired,"upcoming":upcoming})
    } else {
        Value::Null
    };
    let matches = recommendations(db, &open, Mode::Dashboard).await?;
    let count = open.len();
    let mut keys: Vec<_> = open.keys().cloned().collect();
    keys.sort_unstable_by(|a, b| {
        let key = |id: &String| (!matches.contains(id), open[id].times[0].0);
        key(a).cmp(&key(b)).then(a.cmp(b))
    });
    keys.truncate(2);
    let mut delivery = summaries(db, &keys).await?;
    let mut suggestions = vec![];
    for key in keys {
        let mut job = open.remove(&key).ok_or(INVALID)?;
        job.quote(&actor)?;
        suggestions.push(job.render(false, delivery.remove(&key).ok_or(DENIED)?)?);
    }
    let (assignments, sessions, dates) = assignment_overview(db, actor.now).await?;
    Ok(
        json!({"open_count":count,"assignment_count":assignments,"next_session_count":sessions,"next_assignments":dates,
 "matching":!matches.is_empty(),"suggestions":suggestions,"management":management,"as_of":utc(actor.now)}),
    )
}
