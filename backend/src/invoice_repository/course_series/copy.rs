use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_source_run_id: String,
    p_action: String,
    p_options: Option<Value>,
    p_expected_revision: Option<String>,
    p_request_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    template: String,
    title: Option<String>,
    schedule: String,
    first_day: Option<String>,
    delivery: bool,
    venue: bool,
    preparation: bool,
    contact: bool,
    materials: bool,
    offer_id: Option<String>,
    #[serde(default)]
    offer_requirements: bool,
}
fn delivery(config: Value, locations: &[Value], venue: bool) -> Value {
    if config.is_null() {
        return Value::Null;
    }
    let mut output = json!({});
    for key in ["mode", "meeting_platform"] {
        if let Some(v) = config.get(key) {
            output[key] = v.clone()
        }
    }
    if venue && config.get("venue_id").is_some() {
        let selected = locations
            .iter()
            .find(|r| r["archived_at"].is_null() && r["id"] == config["venue_id"]);
        output["venue_id"] = Value::Null;
        output["venue"] = Value::Null;
        if let Some(r) = selected {
            output["venue_id"] = r["id"].clone();
            let mut details = json!({});
            for k in [
                "name",
                "street",
                "house_number",
                "address_line",
                "city",
                "region",
                "postal_code",
                "country",
                "room",
                "building",
                "floor",
                "time_zone",
            ] {
                if let Some(v) = r["details"].get(k) {
                    details[k] = v.clone()
                }
            }
            output["venue"] = details;
        }
    }
    output
}
async fn schedule(
    db: &mut PgConnection,
    o: &Options,
    zone: &TimeZone,
    locations: &[Value],
) -> Result<Vec<Value>> {
    if o.schedule == "none" {
        return Ok(vec![]);
    }
    let rows=sqlx::query("select starts_at::text,ends_at::text,config::text from private.copy_slots order by starts_at::timestamptz,id limit 61").fetch_all(db).await?;
    if rows.len() > 60 {
        return Err(BAD);
    }
    let now = Timestamp::now();
    let delta = if o.schedule == "shift" {
        let first = calendar::day(o.first_day.as_deref().ok_or(BAD)?)?;
        if first < zone.to_datetime(now).date() {
            return Err(BAD);
        }
        let original = zone
            .to_datetime(stamp(rows.first().ok_or(BAD)?.try_get(0)?)?)
            .date();
        first.duration_since(original)
    } else {
        jiff::SignedDuration::ZERO
    };
    let shift = |t: Timestamp| -> Result<Timestamp> {
        if delta == jiff::SignedDuration::ZERO {
            return Ok(t);
        }
        let local = zone.to_datetime(t).checked_add(delta).map_err(|_| BAD)?;
        zone.to_ambiguous_timestamp(local)
            .unambiguous()
            .map_err(|_| BAD)
    };
    let mut slots = vec![];
    let mut times = vec![];
    for row in rows {
        let slot = (
            shift(stamp(row.try_get(0)?)?)?,
            shift(stamp(row.try_get(1)?)?)?,
        );
        if slot.0 >= slot.1
            || times.iter().any(|&old| calendar::overlap(slot, old))
            || o.offer_id.is_some() && slot.0 <= now
        {
            return Err(BAD);
        }
        times.push(slot);
        let overrides = if o.delivery {
            row.try_get::<Option<String>, _>(2)?
                .map(decode)
                .transpose()?
                .map(|c| delivery(c, locations, o.venue))
        } else {
            None
        };
        slots.push(json!({"starts_at":utc(slot.0),"ends_at":utc(slot.1),"override":overrides}));
    }
    Ok(slots)
}
async fn template(
    db: &mut PgConnection,
    mode: &str,
    key: &str,
    title: &str,
    org: Option<&str>,
) -> Result<String> {
    if mode == "reuse" {
        return Ok(key.to_owned());
    }
    if mode == "blank" {
        return Ok(sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_COPY_WRITE_TEMPLATES,
        )
        .bind(title)
        .bind(org)
        .fetch_one(db)
        .await?);
    }
    let result: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_COPY_WRITE_TEMPLATES_2,
    )
    .bind(key)
    .bind(title)
    .fetch_one(&mut *db)
    .await?;
    target(db, &result).await?;
    let selected: Vec<String> = sqlx::query_scalar("select topic_id::text from private.copy_write_topics where template_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?;
    sqlx::query(
        crate::invoice_repository::taxonomy::topics(
            db,
            &selected,
            crate::invoice_repository::taxonomy::sql::SERIES_COPY,
        )
        .await?,
    )
    .bind(&result)
    .bind(key)
    .execute(&mut *db)
    .await?;
    audit(
        db,
        &result,
        "course.template.duplicated",
        json!({"source":key}),
    )
    .await?;
    Ok(result)
}
async fn previous(
    db: &mut PgConnection,
    source: &str,
    request: &str,
    command: &Value,
    linked: bool,
) -> Result<Option<Value>> {
    if linked {
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('client-request:'||auth.uid()::text,0))",
        )
        .execute(&mut *db)
        .await?;
    }
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('training-copy:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    let prior:Option<(String,String)>=sqlx::query_as("select command::text,target_run_id::text from private.copy_write_requests where request_id=$1::text::uuid").bind(request).fetch_optional(&mut *db).await?;
    if let Some((raw, target)) = prior {
        if decode(raw)? != *command {
            return Err(CONFLICT);
        }
        return Ok(Some(json!({"course_run_id":target})));
    }
    sqlx::query("select id from private.calendar_lock_runs where id=$1::text::uuid for share")
        .bind(source)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('training-delivery:'||$1::text,0))")
        .bind(source)
        .execute(db)
        .await?;
    Ok(None)
}
pub(super) async fn copy(db: &mut PgConnection, p: Input) -> Result<Value> {
    let (manager, internal, _) = actor(db, true).await?;
    if !manager || !internal {
        return Err(DENIED);
    }
    let source = id(&p.p_source_run_id)?;
    sqlx::query("select set_config('luminovia.copy_source',$1,true)")
        .bind(&source)
        .execute(&mut *db)
        .await?;
    let save = match p.p_action.as_str() {
        "options" => return offer::options(db).await,
        "preview" => false,
        "save" => true,
        _ => return Err(BAD),
    };
    let options = p.p_options.ok_or(BAD)?;
    let o: Options = parse(options.clone())?;
    let title = o.title.as_deref().unwrap_or("").trim_matches(' ');
    if !matches!(o.template.as_str(), "reuse" | "copy" | "blank")
        || !matches!(o.schedule.as_str(), "shift" | "same" | "none")
        || o.template != "reuse" && !(1..=200).contains(&title.chars().count())
        || o.venue && !o.delivery
    {
        return Err(BAD);
    }
    let selected = o.offer_id.as_deref().map(id).transpose()?;
    if selected.is_some()
        && !sqlx::query_scalar::<_, bool>("select offers from private.calendar_actor")
            .fetch_one(&mut *db)
            .await?
    {
        return Err(DENIED);
    }
    let command = json!({"source":source,"options":options,"revision":p.p_expected_revision});
    let request = p.p_request_id.as_deref().map(id).transpose()?;
    if save {
        if !p.p_expected_revision.as_deref().is_some_and(valid) {
            return Err(BAD);
        }
        if let Some(result) = previous(
            db,
            &source,
            request.as_deref().ok_or(BAD)?,
            &command,
            selected.is_some(),
        )
        .await?
        {
            return Ok(result);
        }
    }
    let run=sqlx::query("select organisation_id::text,template_id::text,time_zone,teaching_language,delivery_type,defaults::text,overrides_enabled,contact::text from private.copy_source").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let org = run.try_get::<Option<&str>, _>(0)?;
    if let Some(key) = org {
        company(db, key).await?
    }
    let key = run.try_get::<&str, _>(1)?;
    let zone = run.try_get::<&str, _>(2)?;
    let language = run.try_get::<Option<&str>, _>(3)?;
    sqlx::query("select id from private.calendar_templates where id=$1::text::uuid for share")
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let original = facts::template(db).await?;
    if !original["owner_organisation_id"].is_null()
        && original["owner_organisation_id"].as_str() != org
        || o.template == "reuse" && !original["archived_at"].is_null()
    {
        return Err(BAD);
    }
    let title = if o.template == "reuse" {
        text(&original["title"])?
    } else {
        title
    };
    let locations = match org {
        Some(company) if o.venue => venues::locations(db, company).await?,
        _ => vec![],
    };
    let defaults = if o.delivery {
        delivery(
            run.try_get::<Option<String>, _>(5)?
                .map(decode)
                .transpose()?
                .unwrap_or_default(),
            &locations,
            o.venue,
        )
    } else {
        Value::Null
    };
    let contact = run.try_get::<Option<&str>, _>(7)?.filter(|_| o.contact);
    let mut tasks = vec![];
    if o.preparation {
        for r in bounded(
            sqlx::query("select label,client_visible from private.copy_tasks order by id limit $1")
                .bind(LIMIT)
                .fetch_all(&mut *db)
                .await?,
        )? {
            tasks.push(
                json!({"label":r.try_get::<&str,_>(0)?,"client_visible":r.try_get::<bool,_>(1)?}),
            );
        }
    }
    let materials = if o.materials && org.is_some() {
        offer::materials(db, &source).await?
    } else {
        vec![]
    };
    let slots = schedule(db, &o, &TimeZone::get(zone).map_err(|_| BAD)?, &locations).await?;
    let (price, requirements) = if let Some(id) = selected {
        if slots.is_empty() {
            return Err(BAD);
        }
        offer::selected(db, &id, o.offer_requirements).await?
    } else {
        (Value::Null, Value::Null)
    };
    let mut plan = json!({"source_run_id":source,"organisation_id":org,"time_zone":zone,"teaching_language":language,"title":title,"sessions":slots,
 "structured_delivery":defaults.is_object(),"preparation_count":tasks.len(),"material_count":materials.len(),"contact":contact.is_some(),
 "offer":price.is_object().then(||json!({"title":price["title"],"currency":price["currency"],"base_total":price["gross_total_amount"],"requirements":requirements.is_object()}))});
    let hash = revision(
        json!({"plan":plan,"options":options,"template":original,"task_labels":tasks,"resources":materials,"contact":contact,"defaults":defaults,"offer":price,"offer_requirements":requirements}),
    );
    if !save {
        plan["revision"] = json!(hash);
        return Ok(plan);
    }
    if p.p_expected_revision.as_deref() != Some(&hash) {
        return Err(CONFLICT);
    }
    let template_id = template(db, &o.template, key, title, org).await?;
    let mode = if o.delivery {
        run.try_get::<&str, _>(4)?
    } else {
        "online"
    };
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    crate::invoice_repository::authoring::template(db, &template_id, None).await?;
    crate::invoice_repository::period::arm_stored_zone(db, zone).await?;
    let destination: String = sqlx::query_scalar(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::business_activity::REVIEWED_CREATED_CALENDAR_NEW_RUN,
        )
        .await?,
    )
    .bind(template_id)
    .bind(org)
    .bind(zone)
    .bind(mode)
    .bind(language)
    .bind(origin)
    .fetch_one(&mut *db)
    .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&destination]).await?;
    crate::invoice_repository::authoring::clear(db).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    target(db, &destination).await?;
    settings(
        db,
        &destination,
        contact,
        &defaults,
        o.schedule != "none" && run.try_get::<Option<bool>, _>(6)?.unwrap_or(false),
    )
    .await?;
    let mut overrides = std::collections::BTreeMap::new();
    let mut times = Vec::with_capacity(slots.len());
    for slot in slots {
        let time = |k: &str| text(&slot[k])?.parse::<Timestamp>().map_err(|_| INVALID);
        let start = time("starts_at")?;
        times.push((start, time("ends_at")?));
        if defaults.is_object() && slot["override"].as_object().is_some_and(|v| !v.is_empty()) {
            overrides.insert(start, slot["override"].to_string());
        }
    }
    let sessions = insert_slots(db, &destination, &times).await?;
    if !overrides.is_empty() {
        let mut ids = Vec::with_capacity(overrides.len());
        let mut configs = Vec::with_capacity(overrides.len());
        for (session, starts_at) in sessions {
            if let Some(config) = overrides.remove(&stamp(&starts_at)?) {
                ids.push(session);
                configs.push(config);
            }
        }
        if !overrides.is_empty() {
            return Err(CONFLICT);
        }
        let count = sqlx::query(
            "insert into private.copy_write_overrides(course_session_id,config)
            select v.id::uuid,v.config::jsonb from unnest($1::text[],$2::text[]) v(id,config)",
        )
        .bind(&ids)
        .bind(configs)
        .execute(&mut *db)
        .await?
        .rows_affected();
        if count != ids.len() as u64 {
            return Err(CONFLICT);
        }
    }
    for task in tasks {
        sqlx::query(crate::activity_facts_sql::COPY_TASK)
            .bind(&destination)
            .bind(text(&task["label"])?)
            .bind(task["client_visible"].as_bool().ok_or(INVALID)?)
            .execute(&mut *db)
            .await?;
    }
    offer::reuse(db, &destination, materials).await?;
    if price.is_object() {
        offer::create(db, &destination, price, requirements).await?;
    }
    sqlx::query("insert into private.copy_write_requests(actor_id,request_id,target_run_id,command) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3::text::jsonb)").bind(request).bind(&destination).bind(command.to_string()).execute(&mut *db).await?;
    audit(
        db,
        &destination,
        "course.run.duplicated",
        json!({"source":source}),
    )
    .await?;
    Ok(json!({"course_run_id":destination}))
}
