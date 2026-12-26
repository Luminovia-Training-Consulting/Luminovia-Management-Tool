use super::*;
use crate::invoice_repository::course_edit_dao::{CourseWrite, EditFields};
mod wire_read_dao;
pub(super) use wire_read_dao::setup_signatures;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlanCourseSeriesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    p_organisation_id: String,
    p_template_id: String,
    p_time_zone: String,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(
            type = "Array<{ delivery_type: string; venue?: string; class_id?: string | null; sessions?: JsonValue; operational_preset?: CourseSeriesPresetSelection | null; pattern?: JsonValue }>"
        )
    )]
    p_runs: Vec<Value>,
    p_request_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseSeriesPresetSelection"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    id: String,
    revision: i32,
    apply_delivery: bool,
}
type Defaults = (Option<String>, Value);
type PresetCache = std::collections::HashMap<(String, i32, bool, String), Defaults>;

async fn preset(
    db: &mut PgConnection,
    org: &str,
    row: &Value,
    cache: &mut PresetCache,
) -> Result<Defaults> {
    if row["operational_preset"].is_null() {
        return Ok((None, Value::Null));
    }
    let s: Selection = parse(row["operational_preset"].clone())?;
    // Only reuse a preset under the same organisation, transaction and delivery
    // mode. The shared lock protects the revision until the series is written.
    let key = (
        id(&s.id)?,
        s.revision,
        s.apply_delivery,
        text(&row["delivery_type"])?.to_owned(),
    );
    if let Some(existing) = cache.get(&key) {
        return Ok(existing.clone());
    }
    let (revision, archived, raw): (i32, Option<String>, String) =
        crate::invoice_repository::projection_dao::calendar_presets_for_id(&key.0)
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if archived.is_some() || revision != s.revision {
        return Err(CONFLICT);
    }
    let config = decode(raw)?;
    let contact = config["contact_id"].as_str().map(id).transpose()?;
    if let Some(key) = &contact {
        crate::invoice_repository::row_dao::calendar_contacts(key)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let mut delivery = Value::Null;
    if !config["delivery"].is_null() {
        let locations = if config["delivery"]["venue_id"].is_string() {
            venues::locations(db, org).await?
        } else {
            vec![]
        };
        let resolved =
            delivery_plan::resolve(config["delivery"].clone(), &Value::Null, true, &locations)?;
        if s.apply_delivery {
            let expected = if resolved["mode"] == "onsite" {
                "onsite"
            } else {
                "online"
            };
            if row["delivery_type"] != expected {
                return Err(BAD);
            }
            delivery = resolved;
        }
    }
    cache.insert(key, (contact.clone(), delivery.clone()));
    Ok((contact, delivery))
}
pub(super) async fn plan(db: &mut PgConnection, p: Input) -> Result<Value> {
    let (manager, internal, _) = actor(db, true).await?;
    let org = id(&p.p_organisation_id)?;
    let template = id(&p.p_template_id)?;
    let zone = TimeZone::get(&p.p_time_zone).map_err(|_| BAD)?;
    let key = p.p_request_id.as_deref().map(id).transpose()?;
    if !(2..=12).contains(&p.p_runs.len()) {
        return Err(BAD);
    }
    if internal && p.p_runs.iter().any(|r| r["class_id"].is_string()) {
        if !manager {
            crate::invoice_repository::row_dao::reader_lms_clients(&org)
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        crate::invoice_repository::row_dao::calendar_platform()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    company(db, &org).await?;
    let digest =
        Sha256::digest(canonical(&json!([org, template, p.p_time_zone, p.p_runs])).as_bytes())
            .to_vec();
    if let Some(request) = &key {
        crate::invoice_repository::context_dao::Lock::actor(
            "course-series-request:",
            format!(":{}", request),
        )
        .acquire(&mut *db)
        .await?;
        let previous = wire_read_dao::previous(db, request, &org).await?;
        if let Some((hash, ids, available)) = previous {
            if hash != digest || available.len() != ids.len() {
                return Err(CONFLICT);
            }
            return Ok(json!({"run_ids":ids,"conflicts":[]}));
        }
    }
    let exam = wire_read_dao::exam_required(db, &template, &org, manager)
        .await?
        .ok_or(DENIED)?;
    let mut runs = Vec::with_capacity(p.p_runs.len());
    let mut defaults = Vec::with_capacity(p.p_runs.len());
    let mut requested_classes = std::collections::BTreeSet::new();
    for row in &p.p_runs {
        if row.as_object().is_none_or(|o| {
            o.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "delivery_type"
                        | "venue"
                        | "class_id"
                        | "sessions"
                        | "operational_preset"
                        | "pattern"
                )
            })
        }) {
            return Err(BAD);
        }
        if !row["class_id"].is_null() {
            requested_classes.insert(id(text(&row["class_id"])?)?);
        }
    }
    if !requested_classes.is_empty() {
        let class_refs: Vec<&str> = requested_classes.iter().map(String::as_str).collect();
        let (sql, args) = crate::invoice_repository::builder::statement(
            sea_query::Query::select()
                .expr_as(crate::invoice_repository::builder::text("id"), "id")
                .from(("private", "calendar_classes"))
                .and_where(crate::invoice_repository::builder::uuid_set(
                    "id",
                    &class_refs,
                ))
                .order_by("id", sea_query::Order::Asc)
                .lock(sea_query::LockType::KeyShare),
        );
        let found: Vec<String> = sqlx::query_scalar_with(sql, args)
            .fetch_all(&mut *db)
            .await?;
        if found.len() != requested_classes.len() {
            return Err(DENIED);
        }
    }
    let mut presets = PresetCache::new();
    for row in &p.p_runs {
        let (mode, venue) = (text(&row["delivery_type"])?, text(&row["venue"])?);
        if !matches!(mode, "online" | "onsite")
            || venue.chars().count() > 500
            || venue.chars().any(char::is_control)
        {
            return Err(BAD);
        }
        let slots = calendar::sessions(row, &zone, false)?;
        let class = if row["class_id"].is_null() {
            None
        } else {
            Some(id(text(&row["class_id"])?)?)
        };
        let config = preset(db, &org, row, &mut presets).await?;
        runs.push(calendar::Run::new(class, mode, venue, &config.1, slots));
        defaults.push(config);
    }
    if key.is_some() {
        lock(db, &org).await?
    }
    let conflicts = calendar::conflicts(db, &runs, &[]).await?;
    if key.is_none() || !conflicts.is_empty() {
        return Ok(json!({"run_ids":[],"conflicts":conflicts}));
    }
    let mut ids = Vec::new();
    crate::invoice_repository::period::arm_zone(db, &p.p_time_zone).await?;
    let mut patterns = json!({});
    let origin = crate::invoice_repository::job_effects::origin(db, Some(&org)).await?;
    for (index, ((input, run), (contact, delivery))) in
        p.p_runs.iter().zip(runs).zip(defaults).enumerate()
    {
        // inserted() clears the setting. The actor and company stay locked.
        if index != 0 {
            crate::invoice_repository::job_effects::set_origin(db, origin).await?;
        }
        crate::invoice_repository::authoring::template(db, &template, None).await?;
        let key = CourseWrite::Series
            .save(
                db,
                EditFields {
                    template: &template,
                    organisation: Some(&org),
                    zone: &p.p_time_zone,
                    delivery: text(&input["delivery_type"])?,
                    venue: text(&input["venue"])?,
                    origin,
                    ..Default::default()
                },
            )
            .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&key]).await?;
        crate::invoice_repository::authoring::clear(db).await?;
        crate::invoice_repository::job_effects::inserted(db).await?;

        target(db, &key).await?;
        insert_slots(db, &key, &run.slots).await?;
        if exam {
            wire_read_dao::require_exam(db, &key).await?;
        }
        audit(
            db,
            &key,
            "course.run.saved",
            json!({"created":true,"session_count":run.slots.len()}),
        )
        .await?;
        settings(db, &key, contact.as_deref(), &delivery, false).await?;
        if let Some(class) = run.class {
            wire_read_dao::assign(db, &key, &org, &class).await?;
            audit(
                db,
                &key,
                "course.class.changed",
                json!({"previous_class_id":null,"class_id":class}),
            )
            .await?;
        }
        if let Some(pattern) = input.get("pattern") {
            patterns[&key] = pattern.clone()
        }
        ids.push(key);
    }
    wire_read_dao::record_request(
        db,
        key,
        digest,
        format!("{{{}}}", ids.join(",")),
        org,
        p.p_time_zone,
        patterns.to_string(),
    )
    .await?;
    Ok(json!({"run_ids":ids,"conflicts":[]}))
}
