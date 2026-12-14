use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    p_organisation_id: String,
    p_mode: String,
    p_lead_hours: i32,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    #[serde(deserialize_with = "nullable_id")]
    p_id: Option<String>,
    p_payload: Value,
}
fn nullable_id<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

pub(super) async fn settings(db: &mut PgConnection, p: Organisation) -> Result<Value> {
    context(db, &id(&p.p_organisation_id)?).await?;
    visibility(db).await?.ok_or(DENIED)
}
pub(super) async fn visibility(db: &mut PgConnection) -> Result<Option<Value>> {
    let Some(r) = sqlx::query(
        "select default_hours,mode,lead_hours,revision from private.catalogue_visibility",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(
        json!({"mode":r.try_get::<Option<&str>,_>("mode")?.unwrap_or("inherit"),
 "lead_hours":r.try_get::<Option<i32>,_>("lead_hours")?.unwrap_or(r.try_get::<i32,_>("default_hours")?),
 "revision":r.try_get::<Option<i32>,_>("revision")?.unwrap_or_default()}),
    ))
}
pub(super) async fn change(db: &mut PgConnection, p: Policy) -> Result<Value> {
    let key = id(&p.p_organisation_id)?;
    actor(db, Some(&key), true, false).await?;
    lock(db).await?;
    policy(db, &key, &p.p_mode, p.p_lead_hours, p.p_expected_revision).await
}
pub(super) async fn policy(
    db: &mut PgConnection,
    key: &str,
    mode: &str,
    hours: i32,
    expected: i32,
) -> Result<Value> {
    if !matches!(
        mode,
        "inherit" | "scheduled" | "on_confirmation" | "management_only"
    ) || !(0..=8760).contains(&hours)
        || expected < 0
    {
        return Err(BAD);
    }
    let current = visibility(db).await?.ok_or(DENIED)?;
    if current["revision"] != expected {
        return Err(STALE);
    }
    let next = expected.checked_add(1).ok_or(STALE)?;
    let n = if expected == 0 {
        sqlx::query("insert into private.catalogue_org_policy(organisation_id,mode,lead_hours,revision) values($1::text::uuid,$2,$3,1)")
 .bind(key).bind(mode).bind(hours).execute(&mut *db).await?
    } else {
        sqlx::query("update private.catalogue_org_policy set mode=$1,lead_hours=$2,revision=$3 where revision=$4")
 .bind(mode).bind(hours).bind(next).bind(expected).execute(&mut *db).await?
    };
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        key,
        "assignment.customer_visibility_changed",
        json!({"mode":mode,"lead_hours":hours}),
    )
    .await?;
    Ok(json!({"mode":mode,"lead_hours":hours,"revision":next}))
}
pub(super) async fn lock(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.catalogue_org_company for update")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let create = p.p_id.is_none();
    let key = match p.p_id {
        Some(key) => id(&key)?,
        None => {
            sqlx::query_scalar("select gen_random_uuid()::text")
                .fetch_one(&mut *db)
                .await?
        }
    };
    let a = actor(db, Some(&key), true, false).await?;
    if !flag(&a, "companies")? {
        return Err(DENIED);
    }
    let req = p
        .p_payload
        .get("premium_request_id")
        .map(|v| id(v.as_str().ok_or(BAD)?))
        .transpose()?;
    if let Some(req) = &req {
        if !create || p.p_payload["archived"] == true {
            return Err(BAD);
        }
        if !(flag(&a, "admin")? || flag(&a, "management")?) {
            return Err(DENIED);
        }
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('organisation-create-premium:'||auth.uid()::text||':'||$1,0))").bind(req).execute(&mut *db).await?;
        if let Some((company,value))=sqlx::query_as::<_,(String,String)>("select organisation_id::text,result::text from private.catalogue_org_history where request_id=$1::text::uuid").bind(req).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&value).map_err(|_|INVALID)?["organisation_created"]!=true{return Err(BAD)}
 return Ok(json!(company))
 }
        premium::platform(db).await?;
    }
    if !create {
        lock(db).await?;
    }
    store(db, &key, &p.p_payload, create).await?;
    if let Some(req) = req {
        let result = premium::entitle(db, &key, true, 0, &req, true).await?;
        if result["status"] != "updated" {
            return Err(STALE);
        }
    }
    Ok(json!(key))
}
pub(super) async fn store(db: &mut PgConnection, key: &str, v: &Value, create: bool) -> Result<()> {
    let name = v["name"].as_str().ok_or(BAD)?.trim();
    if name.is_empty() || name.chars().count() > 200 || name.contains('\0') {
        return Err(BAD);
    }
    let country = if v["country"].is_null() {
        None
    } else {
        Some(string(v, "country", 100)?)
    };
    let field = |k: &str, default: &'static str, max| {
        if v.get(k).is_none() {
            Ok(default)
        } else {
            string(v, k, max)
        }
    };
    let zone = field("time_zone", "Europe/Berlin", 128)?;
    TimeZone::get(zone).map_err(|_| BAD)?;
    let notes = field("private_notes", "", 8000)?;
    let tags = match v.get("tags") {
        Some(value) => serde_json::from_value::<Vec<String>>(value.clone()).map_err(|_| BAD)?,
        None => vec![],
    };
    if tags.len() > 20
        || tags
            .iter()
            .any(|t| t.contains('\0') || t.chars().count() > 60)
    {
        return Err(BAD);
    }
    let archived = match v.get("archived") {
        Some(b) => b.as_bool().ok_or(BAD)?,
        None => false,
    };
    let old: Option<String> = if create {
        None
    } else {
        sqlx::query_scalar("select archived_at::text from private.catalogue_org_company")
            .fetch_one(&mut *db)
            .await?
    };
    let date = archived.then(|| old.unwrap_or_else(|| utc(Timestamp::now())));
    let n=sqlx::query(if create{
 "insert into private.catalogue_org_company(id,name,country,time_zone,industry,city,tags,archived_at) values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8::text::timestamptz)"
 }else{"update private.catalogue_org_company set name=$2,country=$3,time_zone=$4,industry=$5,city=$6,tags=$7,archived_at=$8::text::timestamptz where id=$1::text::uuid"})
 .bind(key).bind(name).bind(country).bind(zone).bind(field("industry","",200)?).bind(field("city","",200)?).bind(tags).bind(date).execute(&mut *db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    if sqlx::query("update private.catalogue_org_notes set private_notes=$1")
        .bind(notes)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        sqlx::query("insert into private.catalogue_org_notes(organisation_id,private_notes) values($1::text::uuid,$2)").bind(key).bind(notes).execute(&mut *db).await?;
    }
    audit(db, key, "organisation.saved", json!({"created":create})).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    #[serde(deserialize_with = "nullable_id")]
    p_id: Option<String>,
    p_organisation_id: String,
    p_payload: Value,
}
pub(super) async fn contact(db: &mut PgConnection, p: Contact) -> Result<Value> {
    let company = id(&p.p_organisation_id)?;
    let key = p.p_id.as_deref().map(id).transpose()?;
    if !flag(&actor(db, Some(&company), true, false).await?, "companies")? {
        return Err(DENIED);
    }
    save_contact(db, &company, key.as_deref(), &p.p_payload)
        .await
        .map(Value::String)
}
pub(super) async fn save_contact(
    db: &mut PgConnection,
    company: &str,
    key: Option<&str>,
    v: &Value,
) -> Result<String> {
    let field = |k: &str| match &v[k] {
        Value::Null => Ok(""),
        Value::String(s) if !s.contains('\0') => Ok(s.as_str()),
        _ => Err(BAD),
    };
    let name = field("name")?.trim();
    let email = field("email")?;
    if name.is_empty()
        || name.chars().count() > 120
        || email.chars().count() > 254
        || (!email.is_empty() && !crate::invoice_repository::links::reachable(name, email, ""))
    {
        return Err(BAD);
    }
    let archived = v
        .get("archived")
        .map(|x| x.as_bool().ok_or(BAD))
        .transpose()?
        .unwrap_or(false);
    context(db, company).await?;
    sqlx::query("select id from private.catalogue_org_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let old = if let Some(k) = key {
        sqlx::query_scalar::<_,Option<String>>("select archived_at::text from private.catalogue_org_contacts where id=$1::text::uuid for update").bind(k).fetch_optional(&mut *db).await?.ok_or(BAD)?
    } else {
        None
    };
    let date = archived.then(|| old.unwrap_or_else(|| utc(Timestamp::now())));
    let sql = if key.is_some() {
        "update private.catalogue_org_contacts set name=$2,position=$3,email=$4,phone=$5,notes=$6,archived_at=$7::text::timestamptz where id=$1::text::uuid returning id::text"
    } else {
        "insert into private.catalogue_org_contacts(organisation_id,name,position,email,phone,notes,archived_at) values($1::text::uuid,$2,$3,$4,$5,$6,$7::text::timestamptz) returning id::text"
    };
    let saved: String = sqlx::query_scalar(sql)
        .bind(key.unwrap_or(company))
        .bind(name)
        .bind(field("position")?)
        .bind(email)
        .bind(field("phone")?)
        .bind(field("notes")?)
        .bind(date)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    audit(
        db,
        &saved,
        "organisation.contact.saved",
        json!({"organisation_id":company,"created":key.is_none()}),
    )
    .await?;
    Ok(saved)
}
