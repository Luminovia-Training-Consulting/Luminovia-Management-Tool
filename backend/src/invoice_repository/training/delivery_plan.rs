//! Structured defaults and per-session exceptions share one revision. Patch
//! only the named sessions, including when overrides are temporarily disabled.
use super::{
    BTreeMap, Deserialize, PgConnection, ReadError, Row, Value,
    delivery_view::delivery,
    json, parse_uuid_bytes,
    readiness::delivery::{complete, effective, secure_url},
    venues,
};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_course_run_id: String,
    p_expected_revision: i32,
    p_payload: Plan,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Plan {
    pub defaults: Value,
    pub overrides_enabled: bool,
    pub overrides: BTreeMap<String, Value>,
}
pub(in crate::invoice_repository) fn resolve(
    mut input: Value,
    prior: &Value,
    base: bool,
    locations: &[Value],
) -> Result<Value> {
    let obj = input.as_object_mut().ok_or(BAD)?;
    if (base || obj.contains_key("mode"))
        && !matches!(
            obj.get("mode").and_then(Value::as_str),
            Some("online" | "onsite" | "hybrid")
        )
    {
        return Err(BAD);
    }
    for (name, value) in obj.iter() {
        if !matches!(
            name.as_str(),
            "mode"
                | "venue_id"
                | "meeting_platform"
                | "meeting_url"
                | "meeting_id"
                | "meeting_access"
                | "teaching_instructions"
        ) {
            return Err(BAD);
        }
        if value.is_null() {
            continue;
        }
        let s = value.as_str().ok_or(BAD)?;
        if s.contains('\0') || s.chars().count() > 2000 {
            return Err(BAD);
        }
        match name.as_str() {
            "meeting_platform" if !matches!(s, "teams" | "zoom" | "meet" | "webex" | "other") => {
                return Err(BAD);
            }
            "meeting_url" if !s.is_empty() && !secure_url(s) => return Err(BAD),
            _ => {}
        }
    }
    if let Some(key) = obj.get("venue_id") {
        let snapshot = if key.is_null() || key == "" {
            Value::Null
        } else {
            let id = key.as_str().ok_or(BAD)?;
            parse_uuid_bytes(id).map_err(|_| BAD)?;
            if prior["venue_id"] == *key && prior["venue"].is_object() {
                prior["venue"].clone()
            } else {
                let location = locations
                    .iter()
                    .find(|row| {
                        row["archived_at"].is_null()
                            && row["id"]
                                .as_str()
                                .is_some_and(|s| s.eq_ignore_ascii_case(id))
                    })
                    .ok_or(BAD)?;
                location["details"].clone()
            }
        };
        obj.insert("venue".to_owned(), snapshot);
    }
    Ok(input)
}
pub(super) async fn save(db: &mut PgConnection, req: Edit) -> Result<Value> {
    apply(
        db,
        &req.p_course_run_id,
        req.p_expected_revision,
        req.p_payload,
        false,
    )
    .await?;
    delivery(db, &req.p_course_run_id).await
}
pub(in crate::invoice_repository) async fn apply(
    db: &mut PgConnection,
    id: &str,
    expected: i32,
    plan: Plan,
    will_publish: bool,
) -> Result<()> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    if expected < 0 || plan.overrides.len() > 60 {
        return Err(BAD);
    }
    let row=sqlx::query("select published,company_platform from private.delivery_runs where id=$1::text::uuid and manager")
        .bind(id).fetch_optional(&mut *db).await?.ok_or(ReadError::Denied)?;
    let check = will_publish || row.try_get::<bool, _>("published")?;
    let company = row
        .try_get::<Option<bool>, _>("company_platform")?
        .unwrap_or_default();
    let before = delivery(db, id).await?;
    if before["can_edit"] != true || before["revision"] != expected {
        return Err(ReadError::Conflict);
    }
    let needs_locations = plan
        .overrides
        .values()
        .chain([&plan.defaults])
        .any(|config| config["venue_id"].is_string());
    let locations = if needs_locations && let Some(org) = before["organisation_id"].as_str() {
        venues::locations(db, org).await?
    } else {
        Vec::new()
    };
    let defaults = resolve(plan.defaults, &before["defaults"], true, &locations)?;
    let mut pending = BTreeMap::new();
    for (key, value) in plan.overrides {
        parse_uuid_bytes(&key).map_err(|_| BAD)?;
        if pending.insert(key.to_ascii_lowercase(), value).is_some() {
            return Err(BAD);
        }
    }
    let mut resets = Vec::new();
    let mut updates = Vec::new();
    let mut inserts = Vec::new();
    for s in before["sessions"].as_array().ok_or(ReadError::Invalid)? {
        let key = s["id"].as_str().ok_or(ReadError::Invalid)?;
        let prior = &s["override"];
        let current = match pending.remove(key) {
            None => {
                if prior.is_null() {
                    None
                } else {
                    Some(prior.to_string())
                }
            }
            Some(v) if v.is_null() || v == json!({}) => {
                resets.push(key);
                None
            }
            Some(v) => {
                let text = resolve(v, prior, false, &locations)?.to_string();
                if prior.is_null() {
                    inserts.push((key, text.clone()));
                } else {
                    updates.push((key, text.clone()));
                }
                Some(text)
            }
        };
        if check
            && !complete(&effective(
                &defaults,
                current.as_deref(),
                plan.overrides_enabled,
                company,
            )?)
        {
            return Err(BAD);
        }
    }
    if !pending.is_empty() {
        return Err(ReadError::Denied);
    }
    let changed = if expected == 0 {
        sqlx::query("insert into private.write_delivery_plan(course_run_id,defaults,overrides_enabled) values($1::text::uuid,$2::text::jsonb,$3)")
            .bind(id).bind(defaults.to_string()).bind(plan.overrides_enabled).execute(&mut *db).await?
    } else {
        sqlx::query("update private.write_delivery_plan set defaults=$2::text::jsonb,overrides_enabled=$3,revision=$4
            where course_run_id=$1::text::uuid and revision=$5")
            .bind(id).bind(defaults.to_string()).bind(plan.overrides_enabled)
            .bind(expected.checked_add(1).ok_or(BAD)?).bind(expected).execute(&mut *db).await?
    };
    if changed.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    if !resets.is_empty() {
        sqlx::query("delete from private.write_delivery_override where course_session_id=any($1::text[]::uuid[])")
            .bind(resets).execute(&mut *db).await?;
    }
    for (rows,sql) in [(inserts,"insert into private.write_delivery_override(course_session_id,config)
        select id::uuid,body::jsonb from unnest($1::text[],$2::text[]) as x(id,body)"),
        (updates,"update private.write_delivery_override set config=x.body::jsonb from unnest($1::text[],$2::text[]) as x(id,body)
         where course_session_id=x.id::uuid")] {
        if rows.is_empty(){continue;}
        let n=rows.len();
        let (keys,contents):(Vec<_>,Vec<_>)=rows.into_iter().unzip();
        let saved=sqlx::query(sql).bind(keys).bind(contents).execute(&mut *db).await?;
        if saved.rows_affected()!=n as u64{return Err(ReadError::Conflict);}
    }
    Ok(())
}
