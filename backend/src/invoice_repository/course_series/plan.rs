use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_organisation_id: String,
    p_template_id: String,
    p_time_zone: String,
    p_runs: Vec<Value>,
    p_request_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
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
    let (revision, archived, raw): (i32, Option<String>, String) = sqlx::query_as(
        "select revision,archived_at::text,config::text from private.calendar_presets where id=$1::text::uuid for share",
    ).bind(&key.0).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if archived.is_some() || revision != s.revision {
        return Err(CONFLICT);
    }
    let config = decode(raw)?;
    let contact = config["contact_id"].as_str().map(id).transpose()?;
    if let Some(key) = &contact {
        sqlx::query("select id from private.calendar_contacts where id=$1::text::uuid for share")
            .bind(key)
            .fetch_optional(&mut *db)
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
            sqlx::query("select organisation_id from private.reader_lms_clients where organisation_id=$1::text::uuid").bind(&org).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
        sqlx::query("select enabled from private.calendar_platform for share")
            .fetch_optional(&mut *db)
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
        let previous:Option<(Vec<u8>,Vec<String>,Vec<String>)>=sqlx::query_as(
            "select request_digest,run_ids::text[],array(select r.id::text from private.calendar_runs r
              where r.id=any(q.run_ids) and r.organisation_id=$2::text::uuid)
             from private.calendar_requests q where request_id=$1::text::uuid and actor_id=auth.uid()")
            .bind(request).bind(&org).fetch_optional(&mut *db).await?;
        if let Some((hash, ids, available)) = previous {
            if hash != digest || available.len() != ids.len() {
                return Err(CONFLICT);
            }
            return Ok(json!({"run_ids":ids,"conflicts":[]}));
        }
    }
    let exam:bool=sqlx::query_scalar("select exam_required from private.calendar_templates where id=$1::text::uuid and archived_at is null and (owner_organisation_id=$2::text::uuid or ($3 and owner_organisation_id is null)) and ($3 or (building_block_id is null and building_block_source_id is null)) for share").bind(&template).bind(&org).bind(manager).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let mut runs = Vec::with_capacity(p.p_runs.len());
    let mut defaults = Vec::with_capacity(p.p_runs.len());
    let mut locked_classes = std::collections::HashSet::new();
    let mut presets = PresetCache::new();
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
            let key = id(text(&row["class_id"])?)?;
            if locked_classes.insert(key.clone()) {
                sqlx::query(
                    "select id from private.calendar_classes where id=$1::text::uuid for key share",
                )
                .bind(&key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            }
            Some(key)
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
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::taxonomy::arm(
                db,
                crate::invoice_repository::business_activity::REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
            )
            .await?,
        )
        .bind(&template)
        .bind(&org)
        .bind(&p.p_time_zone)
        .bind(text(&input["delivery_type"])?)
        .bind(text(&input["venue"])?)
        .bind(origin)
        .fetch_one(&mut *db)
        .await?;
        crate::invoice_repository::taxonomy::owners(db, &[&key]).await?;
        crate::invoice_repository::authoring::clear(db).await?;
        crate::invoice_repository::job_effects::inserted(db).await?;

        target(db, &key).await?;
        insert_slots(db, &key, &run.slots).await?;
        if exam {
            sqlx::query(crate::invoice_repository::business_activity::CREATED_CALENDAR_EXAM)
                .bind(&key)
                .execute(&mut *db)
                .await?;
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
            sqlx::query(crate::invoice_repository::business_activity::CREATED_CALENDAR_ASSIGNMENT)
                .bind(&key)
                .bind(&org)
                .bind(&class)
                .execute(&mut *db)
                .await?;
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
    sqlx::query("insert into private.calendar_requests(actor_id,request_id,request_digest,run_ids,organisation_id,time_zone,patterns) values(auth.uid(),$1::text::uuid,$2,$3::text::uuid[],$4::text::uuid,$5,$6::text::jsonb)").bind(key).bind(digest).bind(format!("{{{}}}",ids.join(","))).bind(org).bind(p.p_time_zone).bind(patterns.to_string()).execute(db).await?;
    Ok(json!({"run_ids":ids,"conflicts":[]}))
}
