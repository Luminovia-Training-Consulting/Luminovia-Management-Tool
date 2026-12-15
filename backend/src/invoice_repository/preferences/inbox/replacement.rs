use super::super::super::contracts::Versions;
use super::*;
pub(super) async fn resolve(
    db: &mut PgConnection,
    s: &Scope,
    rows: &[Notice],
    out: &mut Targets,
) -> Result<()> {
    let kinds = ["replacement_available", "replacement_completed"];
    let ids = selected(rows, &kinds);
    if ids.is_empty() {
        return Ok(());
    }
    let mut titles = BTreeMap::<String, String>::new();
    let mut pending = BTreeSet::<String>::new();
    for r in sqlx::query("select id::text,title,status,assignment,job_status,lifecycle_version,job_version,involved,manager,teacher,unblocked,invited,invoiced,assigned,emergency,rejected
 from private.notice_replacements where id=any($1::text[]::uuid[])").bind(ids).fetch_all(&mut *db).await?{
 let id:String=r.try_get("id")?;
 if !r.try_get::<bool,_>("manager")?&&!r.try_get::<Option<bool>,_>("involved")?.unwrap_or_default(){
 if !candidate(&r)?{continue}
 pending.insert(id.clone());
 }
 titles.insert(id,r.try_get("title")?);
 }
    if !pending.is_empty() {
        let eligible = eligible(db, s.at, &pending).await?;
        titles.retain(|id, _| !pending.contains(id) || eligible.contains(id));
    }
    for n in rows.iter().filter(|n| kinds.contains(&n.kind.as_str())) {
        if let Some(title) = n.resource.as_ref().and_then(|k| titles.get(k)) {
            out.put(n, "/replacements".into(), title)
        }
    }
    Ok(())
}
pub(in crate::invoice_repository) fn candidate(r: &sqlx::postgres::PgRow) -> Result<bool> {
    Ok(!(r.try_get::<&str, _>("status")? != "open"
        || r.try_get::<&str, _>("assignment")? != "confirmed"
        || r.try_get::<&str, _>("job_status")? == "archived"
        || r.try_get::<i32, _>("lifecycle_version")? != r.try_get::<i32, _>("job_version")?
        || !r.try_get::<bool, _>("teacher")?
        || !r.try_get::<bool, _>("unblocked")?
        || r.try_get::<Option<bool>, _>("invited")? != Some(true)
        || r.try_get::<bool, _>("invoiced")?
        || r.try_get::<bool, _>("assigned")?
        || r.try_get::<bool, _>("emergency")?
        || r.try_get::<bool, _>("rejected")?))
}
pub(in crate::invoice_repository) async fn eligible(
    db: &mut PgConnection,
    now: Timestamp,
    ids: &BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let mut allowed = BTreeSet::new();
    let (exempt, cv): (bool, bool) = sqlx::query_as("select exempt,cv from private.notice_teacher")
        .fetch_one(&mut *db)
        .await?;
    if !exempt && !cv {
        return Ok(allowed);
    }
    let agreements = if exempt {
        vec![]
    } else {
        sqlx::query("select id::text,parent_contract_id::text,version as contract_version,effective_from::text,expires_at::text,status,revoked_at is not null as revoked
 from private.notice_agreements").fetch_all(&mut *db).await?
    };
    let mut groups = BTreeMap::<String, Vec<(Timestamp, Timestamp)>>::new();
    for row in sqlx::query(
        "select id::text,starts_at::text,ends_at::text from private.notice_replacement_slots
 where id=any($1::text[]::uuid[])",
    )
    .bind(ids.iter().collect::<Vec<_>>())
    .fetch_all(&mut *db)
    .await?
    {
        groups.entry(row.try_get("id")?).or_default().push((
            stamp(row.try_get("starts_at")?)?,
            stamp(row.try_get("ends_at")?)?,
        ));
    }
    let Some(end) = groups.values().flatten().map(|(_, b)| *b).max() else {
        return Ok(allowed);
    };
    // Merge the actor's commitments once. Half-open intervals permit back-to-back work.
    let mut busy = Vec::<(Timestamp, Timestamp)>::new();
    for (a, b) in sqlx::query_as::<_, (String, String)>(
        "select starts_at::text,ends_at::text from private.notice_busy b
 where starts_at<$1::text::timestamptz and ends_at>$2::text::timestamptz order by b.starts_at",
    )
    .bind(utc(end))
    .bind(utc(now))
    .fetch_all(db)
    .await?
    {
        let (a, b) = (stamp(&a)?, stamp(&b)?);
        if let Some(last) = busy.last_mut()
            && last.1 >= a
        {
            last.1 = last.1.max(b)
        } else {
            busy.push((a, b))
        }
    }
    let mut versions = Versions::new(&agreements)?;
    for (id, slots) in groups {
        let first = slots.iter().map(|(a, _)| *a).min().ok_or(INVALID)?;
        if first <= now {
            continue;
        }
        let end = slots.iter().map(|(_, b)| *b).max().ok_or(INVALID)?;
        if !exempt
            && versions
                .covering(first.as_microsecond(), end.as_microsecond())?
                .is_none()
        {
            continue;
        }
        if !slots.iter().any(|(a, b)| {
            busy.get(busy.partition_point(|(_, y)| y <= a))
                .is_some_and(|(x, _)| x < b)
        }) {
            allowed.insert(id);
        }
    }
    Ok(allowed)
}
