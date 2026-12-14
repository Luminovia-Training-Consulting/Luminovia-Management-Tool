use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_course_id: String,
    p_revision: String,
    p_confirm: bool,
    p_changes: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_course_id: String,
}
struct Series {
    owner: String,
    request: String,
    zone: String,
    revision: String,
    runs: Vec<Value>,
}
async fn load(
    db: &mut PgConnection,
    key: &str,
    write: bool,
    confirm: bool,
) -> Result<Option<Series>> {
    let (manager, _, active) = actor(db, write).await?;
    let (org, zone): (Option<String>, String) = sqlx::query_as(
        "select organisation_id::text,time_zone from private.calendar_runs where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let Some(org) = org else { return Ok(None) };
    if write {
        company(db, &org).await?;
    }
    if confirm {
        lock(db, &org).await?;
    }
    sqlx::query("select set_config('luminovia.series_anchor',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    let Some(saved)=sqlx::query("select actor_id::text,request_id::text,organisation_id::text,time_zone,patterns::text,to_jsonb(run_ids)::text,actor_id=auth.uid() from private.calendar_receipt").fetch_optional(&mut *db).await? else{return Ok(None)};
    if !manager && !saved.try_get::<bool, _>(6)?
        || saved
            .try_get::<Option<&str>, _>(2)?
            .is_some_and(|s| s != org)
        || saved
            .try_get::<Option<&str>, _>(3)?
            .is_some_and(|s| s != zone)
    {
        return Err(DENIED);
    }
    let owner: String = saved.try_get(0)?;
    let request: String = saved.try_get(1)?;
    let patterns = decode(saved.try_get(4)?)?;
    let ids: Vec<String> = parse(decode(saved.try_get(5)?)?)?;
    if confirm {
        sqlx::query("select request_id from private.calendar_change where actor_id=$1::text::uuid and request_id=$2::text::uuid for update").bind(&owner).bind(&request).fetch_optional(&mut *db).await?.ok_or(CONFLICT)?;
        let keys = format!("{{{}}}", ids.join(","));
        sqlx::query("select id from private.calendar_lock_runs where id=any($1::text::uuid[]) order by id for update").bind(&keys).execute(&mut *db).await?;
        sqlx::query("select id from private.calendar_templates where id in(select template_id from private.calendar_lock_runs where id=any($1::text::uuid[])) order by id for share").bind(&keys).execute(&mut *db).await?;
        sqlx::query("select id from private.calendar_lock_slots where course_run_id=any($1::text::uuid[]) order by id for update").bind(&keys).execute(&mut *db).await?;
    }
    let mut runs = Vec::new();
    for id in ids {
        let r=sqlx::query("select published,archived,allocated,enrolled,owned,class_id::text,delivery_type,venue,defaults::text from private.calendar_details where id=$1::text::uuid and organisation_id=$2::text::uuid and time_zone=$3").bind(&id).bind(&org).bind(&zone).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let mut editable = active
            && !r.try_get::<bool, _>(0)?
            && !r.try_get::<bool, _>(1)?
            && !r.try_get::<bool, _>(2)?
            && !r.try_get::<bool, _>(3)?
            && (manager || r.try_get::<bool, _>(4)?);
        let mut sessions = vec![];
        let mut keys = vec![];
        for s in bounded(sqlx::query("select id::text,starts_at::text,ends_at::text,linked from private.calendar_history where course_run_id=$1::text::uuid order by starts_at::timestamptz,ends_at::timestamptz,id limit $2").bind(&id).bind(LIMIT).fetch_all(&mut *db).await?)?{
 editable &= stamp(s.try_get(1)?)?>Timestamp::now()&&!s.try_get::<bool,_>(3)?;
 keys.push(s.try_get::<String,_>(0)?);
 sessions.push(json!({"starts_at":instant(s.try_get(1)?)?,"ends_at":instant(s.try_get(2)?)?}));
 }
        let defaults = r.try_get::<Option<String>, _>(8)?.map(decode).transpose()?;
        runs.push(json!({"id":id,"pattern":patterns[&id],"sessions":sessions,"editable":editable&&!keys.is_empty(),"class":r.try_get::<Option<&str>,_>(5)?,"delivery":[r.try_get::<&str,_>(6)?,r.try_get::<&str,_>(7)?,defaults],"session_ids":(!keys.is_empty()).then_some(keys)}));
    }
    let revision = revision(json!([org, zone, runs]));
    Ok(Some(Series {
        owner,
        request,
        zone,
        revision,
        runs,
    }))
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let Some(mut series) = load(db, &id(&p.p_course_id)?, false, false).await? else {
        return Ok(Value::Null);
    };
    for r in &mut series.runs {
        let obj = r.as_object_mut().ok_or(INVALID)?;
        for k in ["class", "delivery", "session_ids"] {
            obj.remove(k);
        }
    }
    Ok(json!({"revision":series.revision,"time_zone":series.zone,"runs":series.runs}))
}
pub(super) async fn revise(db: &mut PgConnection, p: Input) -> Result<Value> {
    if !valid(&p.p_revision) || !(1..=12).contains(&p.p_changes.len()) {
        return Err(BAD);
    }
    let saved = load(db, &id(&p.p_course_id)?, true, p.p_confirm)
        .await?
        .ok_or(DENIED)?;
    if saved.revision != p.p_revision {
        return Err(CONFLICT);
    }
    let zone = TimeZone::get(&saved.zone).map_err(|_| BAD)?;
    let mut ids = vec![];
    let mut runs = vec![];
    let mut patterns = json!({});
    for row in &p.p_changes {
        if row.as_object().is_none_or(|o| o.len() != 3) {
            return Err(BAD);
        }
        let key = id(text(&row["id"])?)?;
        if ids.contains(&key) {
            return Err(BAD);
        }
        let old = saved.runs.iter().find(|r| r["id"] == key).ok_or(DENIED)?;
        if old["editable"] != true {
            return Err(CONFLICT);
        }
        let delivery = &old["delivery"];
        runs.push(calendar::Run::new(
            old["class"].as_str().map(str::to_owned),
            text(&delivery[0])?,
            text(&delivery[1])?,
            &delivery[2],
            calendar::sessions(row, &zone, true)?,
        ));
        patterns[&key] = row["pattern"].clone();
        ids.push(key);
    }
    let conflicts = calendar::conflicts(db, &runs, &ids).await?;
    if !p.p_confirm || !conflicts.is_empty() {
        return Ok(json!({"run_ids":[],"conflicts":conflicts}));
    }
    for (key, run) in ids.iter().zip(runs) {
        target(db, key).await?;
        let mut keep = vec![];
        for row in
            sqlx::query("select id::text,starts_at::text,ends_at::text from private.calendar_slots")
                .fetch_all(&mut *db)
                .await?
        {
            let slot = (stamp(row.try_get(1)?)?, stamp(row.try_get(2)?)?);
            if run.slots.contains(&slot) {
                keep.push(slot)
            } else {
                sqlx::query(crate::invoice_repository::business_activity::DELETED_CALENDAR_SLOTS)
                    .bind(row.try_get::<String, _>(0)?)
                    .execute(&mut *db)
                    .await?;
            }
        }
        for &slot in &run.slots {
            if !keep.contains(&slot) {
                insert_slot(db, key, slot).await?;
            }
        }
        audit(
            db,
            key,
            "course.series.pattern_changed",
            json!({"session_count":run.slots.len()}),
        )
        .await?;
    }
    sqlx::query("update private.calendar_change set patterns=patterns||$3::text::jsonb where actor_id=$1::text::uuid and request_id=$2::text::uuid returning request_id").bind(saved.owner).bind(saved.request).bind(patterns.to_string()).fetch_optional(db).await?.ok_or(CONFLICT)?;
    Ok(json!({"run_ids":ids,"conflicts":[]}))
}
