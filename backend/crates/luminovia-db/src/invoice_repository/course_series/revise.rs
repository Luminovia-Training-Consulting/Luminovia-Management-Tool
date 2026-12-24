use super::*;
mod history;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReviseCourseSeriesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    p_course_id: String,
    p_revision: String,
    p_confirm: bool,
    p_changes: Vec<Value>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseSeriesForRunInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    p_course_id: String,
}
struct Series {
    owner: String,
    request: String,
    zone: String,
    revision: String,
    runs: Vec<Value>,
    patterns: Value,
}
async fn load(
    db: &mut PgConnection,
    key: &str,
    write: bool,
    confirm: bool,
) -> Result<Option<Series>> {
    let (manager, _, active) = actor(db, write).await?;
    let (org, zone): (Option<String>, String) =
        crate::invoice_repository::projection_dao::calendar_runs_for_id(key)
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let Some(org) = org else { return Ok(None) };
    if write {
        company(db, &org).await?;
    }
    if confirm {
        lock(db, &org).await?;
    }
    local_context!(&mut *db, "series_anchor" => key).await?;
    let Some(saved) = dao::receipt(db).await? else {
        return Ok(None);
    };
    let owner: String = saved.try_get("actor_id")?;
    if !manager && owner != saved.try_get::<&str, _>("caller")?
        || saved
            .try_get::<Option<&str>, _>("organisation_id")?
            .is_some_and(|s| s != org)
        || saved
            .try_get::<Option<&str>, _>("time_zone")?
            .is_some_and(|s| s != zone)
    {
        return Err(DENIED);
    }
    let request: String = saved.try_get("request_id")?;
    let patterns = decode(saved.try_get("patterns")?)?;
    let ids: Vec<String> = saved.try_get("run_ids")?;
    if confirm && !dao::lock_revision(db, &owner, &request, &ids).await? {
        return Err(CONFLICT);
    }
    let runs = history::runs(db, ids, &org, &zone, &patterns, active, manager).await?;
    let revision = revision(json!([org, zone, runs]));
    Ok(Some(Series {
        owner,
        request,
        zone,
        revision,
        runs,
        patterns,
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
    // The receipt lock and original-value predicate guard the entire merge,
    // including unchanged runs that were not part of this edit.
    let original = saved.patterns.to_string();
    let mut patterns = saved.patterns;
    if !patterns.is_object() {
        return Err(CONFLICT);
    }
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
        let mut additions = run
            .slots
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let mut removals = Vec::new();
        for row in bounded(
            crate::invoice_repository::projection_dao::calendar_slots_bounded()
                .row_all(&mut *db)
                .await?,
        )? {
            let slot = (stamp(row.try_get(1)?)?, stamp(row.try_get(2)?)?);
            if !additions.remove(&slot) {
                removals.push(row.try_get::<String, _>(0)?);
            }
        }
        if !removals.is_empty() {
            let count = slots_dao::remove(db, &removals).await?;
            if count != removals.len() as u64 {
                return Err(CONFLICT);
            }
        }
        insert_slots(db, key, &additions.into_iter().collect::<Vec<_>>()).await?;
        audit(
            db,
            key,
            "course.series.pattern_changed",
            json!({"session_count":run.slots.len()}),
        )
        .await?;
    }
    crate::invoice_repository::mutation_dao::update_calendar_change(
        db,
        saved.owner,
        saved.request,
        patterns.to_string(),
        original,
    )
    .await?
    .ok_or(CONFLICT)?;
    Ok(json!({"run_ids":ids,"conflicts":[]}))
}
