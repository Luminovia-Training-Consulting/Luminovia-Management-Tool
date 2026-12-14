//! Portable operation fields and revision tokens. The complete venue,
//! preset and delivery records are used only for lossless native writes.
use super::*;
use sha2::{Digest, Sha256};

const VENUE: &[&str] = &[
    "name",
    "street",
    "house_number",
    "address_line",
    "postal_code",
    "city",
    "region",
    "country",
    "building",
    "floor",
    "room",
    "time_zone",
    "parking",
    "transport",
    "accessibility",
    "equipment",
];
const DELIVERY: &[&str] = &["mode", "venue_id", "meeting_platform"];
const CONFIG: &[&str] = &[
    "time_zone",
    "delivery",
    "contact_id",
    "starts_at",
    "ends_at",
];
const TEMPLATE: &[&str] = &["title", "shared", "archived", "items"];

fn pick(source: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|&k| source.get(k).map(|v| (k.to_owned(), v.clone())))
            .collect(),
    )
}
fn only(v: &Value, keys: &[&str]) -> Result<()> {
    if v.as_object()
        .is_none_or(|o| o.keys().any(|k| !keys.contains(&k.as_str())))
    {
        return Err(BAD);
    }
    Ok(())
}
fn overlay(mut base: Value, patch: &Value) -> Result<Value> {
    base.as_object_mut()
        .ok_or(INVALID)?
        .extend(patch.as_object().ok_or(BAD)?.clone());
    Ok(base)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn sessions(v: &Value) -> Result<&[Value]> {
    v["sessions"].as_array().map(Vec::as_slice).ok_or(INVALID)
}
struct Record {
    version: Option<i32>,
    values: Value,
    private: Value,
}
impl Record {
    fn new(version: i32, values: Value, private: Value) -> Self {
        Self {
            version: Some(version),
            values,
            private,
        }
    }
    fn revision(&self, kind: &str, key: &str) -> String {
        let source = canonical(&json!([kind, key, self.version, self.values]));
        format!("{:x}", Sha256::digest(source.as_bytes()))
    }
    fn receipt(self, kind: &str, key: &str) -> Value {
        json!({"id":key,"revision":self.revision(kind,key),"values":self.values})
    }
}

async fn empty(db: &mut PgConnection, kind: &str, patch: &Value) -> Result<Record> {
    if kind == "work_template" {
        return Ok(Record::new(
            0,
            json!({"shared":false,"archived":false}),
            Value::Null,
        ));
    }
    let org = id(patch["organisation_id"].as_str().ok_or(BAD)?)?;
    match kind {
        "training_venue" => Ok(Record::new(
            0,
            json!({"organisation_id":org,"details":{},"is_default":false,"archived":false}),
            json!({}),
        )),
        "training_operational_preset" => {
            sqlx::query("select id from private.work_clients where id=$1::text::uuid")
                .bind(&org)
                .fetch_optional(db)
                .await?
                .ok_or(DENIED)?;
            let config = json!({"time_zone":null,"delivery":null,"contact_id":null,"starts_at":null,"ends_at":null});
            Ok(Record::new(
                0,
                json!({"organisation_id":org,"name":null,"config":config,"archived":false}),
                config,
            ))
        }
        _ => Err(BAD),
    }
}
async fn load(db: &mut PgConnection, kind: &str, key: &str, update: bool) -> Result<Record> {
    match kind {
        "training_venue" => {
            let (org,version,raw,default,archived):(String,i32,String,bool,bool)=sqlx::query_as(
 "select organisation_id::text,revision,details::text,is_default,archived_at is not null from private.work_venues where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
            let details = parse(&raw)?;
            Ok(Record::new(
                version,
                json!({"organisation_id":org,"details":pick(&details,VENUE),"is_default":default,"archived":archived}),
                details,
            ))
        }
        "training_delivery" => {
            if update {
                sqlx::query("select id from private.plan_ops_course_lock where id=$1::text::uuid for no key update").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            }
            let native = call(db, "training_delivery_view", json!({"p_course_run_id":key})).await?;
            if !native["defaults"].is_object() {
                return Err(DENIED);
            }
            let version = native["revision"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or(INVALID)?;
            let mut slots = vec![];
            let mut overrides = json!({});
            for s in sessions(&native)? {
                let config = pick(&s["override"], DELIVERY);
                if config != json!({}) {
                    overrides[s["id"].as_str().ok_or(INVALID)?] = config;
                }
                slots.push(pick(s, &["id", "starts_at", "ends_at"]));
            }
            Ok(Record::new(
                version,
                json!({"organisation_id":native["organisation_id"],"can_edit":native["can_edit"],"defaults":pick(&native["defaults"],DELIVERY),
 "overrides_enabled":native["overrides_enabled"],"overrides":overrides,"sessions":slots}),
                native,
            ))
        }
        "company_dispatch_settings" => {
            if update {
                sqlx::query("select id from private.plan_ops_company_lock where id=$1::text::uuid for update").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            }
            let contact: Option<String> = sqlx::query_scalar(
                "select contact_id::text from private.plan_ops_dispatch where id=$1::text::uuid",
            )
            .bind(key)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
            Ok(Record {
                version: None,
                values: json!({"contact_id":contact}),
                private: Value::Null,
            })
        }
        "training_operational_preset" => {
            let (org,version,name,raw,archived):(String,i32,String,String,bool)=sqlx::query_as(
 "select organisation_id::text,revision,name,config::text,archived from private.plan_ops_presets where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
            let config = parse(&raw)?;
            let mut portable = pick(&config, CONFIG);
            portable["delivery"] = if config["delivery"].is_object() {
                pick(&config["delivery"], DELIVERY)
            } else {
                Value::Null
            };
            Ok(Record::new(
                version,
                json!({"organisation_id":org,"name":name,"config":portable,"archived":archived}),
                config,
            ))
        }
        "work_template" => {
            let (version,title,shared,archived,raw):(i32,String,bool,bool,String)=sqlx::query_as(
 "select version,title,shared,archived,items::text from private.plan_ops_templates where id=$1::text::uuid")
 .bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
            let items = parse(&raw)?
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .map(|v| pick(v, &["title", "days"]))
                .collect::<Vec<_>>();
            Ok(Record::new(
                version,
                json!({"title":title,"shared":shared,"archived":archived,"items":items}),
                Value::Null,
            ))
        }
        _ => Err(BAD),
    }
}
fn delivery(native: &Value, patch: &Value) -> Result<Value> {
    if native["can_edit"] != true {
        return Err(STALE);
    }
    only(patch, &["defaults", "overrides_enabled", "overrides"])?;
    let mut defaults = native["defaults"].clone();
    defaults.as_object_mut().ok_or(INVALID)?.remove("venue");
    if let Some(fields) = patch.get("defaults") {
        only(fields, DELIVERY)?;
        defaults = overlay(defaults, fields)?;
    }
    let mut changes = json!({});
    if let Some(overrides) = patch.get("overrides") {
        let overrides = overrides.as_object().ok_or(BAD)?;
        for s in sessions(native)? {
            let key = s["id"].as_str().ok_or(INVALID)?;
            let Some(fields) = overrides.get(key) else {
                continue;
            };
            let mut prior = s["override"].as_object().cloned().unwrap_or_default();
            prior.remove("venue");
            if fields.is_null() {
                for k in DELIVERY {
                    prior.remove(*k);
                }
                changes[key] = Value::Object(prior);
            } else {
                only(fields, DELIVERY)?;
                changes[key] = overlay(Value::Object(prior), fields)?;
            }
        }
        if changes.as_object().ok_or(INVALID)?.len() != overrides.len() {
            return Err(DENIED);
        }
    }
    Ok(
        json!({"defaults":defaults,"overrides_enabled":patch.get("overrides_enabled").unwrap_or(&native["overrides_enabled"]),"overrides":changes}),
    )
}
fn directory(record: &Record, patch: &Value, venue: bool) -> Result<Value> {
    if venue {
        only(
            patch,
            &["organisation_id", "details", "is_default", "archived"],
        )?;
    } else {
        only(patch, &["organisation_id", "name", "config", "archived"])?;
    }
    if patch
        .get("organisation_id")
        .is_some_and(|v| v != &record.values["organisation_id"])
    {
        return Err(BAD);
    }
    let mut payload = overlay(record.values.clone(), patch)?;
    payload
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("organisation_id");
    if venue {
        let details = patch.get("details").cloned().unwrap_or_else(|| json!({}));
        only(&details, VENUE)?;
        payload["details"] = overlay(record.private.clone(), &details)?;
    } else {
        let mut config = patch.get("config").cloned().unwrap_or_else(|| json!({}));
        only(&config, CONFIG)?;
        if let Some(change) = config.get("delivery") {
            let prior = if record.private["delivery"].is_null() {
                json!({"venue_id":null,"meeting_platform":null,"teaching_instructions":""})
            } else {
                record.private["delivery"].clone()
            };
            if change.is_null() {
                if prior["teaching_instructions"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                {
                    return Err(BAD);
                }
            } else {
                only(change, DELIVERY)?;
                config["delivery"] = overlay(prior, change)?;
            }
        }
        payload["config"] = overlay(record.private.clone(), &config)?;
    }
    Ok(payload)
}
fn title(v: &Value) -> Result<&str> {
    let title = v.as_str().ok_or(BAD)?.trim_matches(' ');
    if !(1..=200).contains(&title.chars().count()) || title.contains('\0') {
        return Err(BAD);
    }
    Ok(title)
}
async fn save_template(
    db: &mut PgConnection,
    key: Option<&str>,
    version: i32,
    payload: Value,
) -> Result<String> {
    only(&payload, TEMPLATE)?;
    let name = title(&payload["title"])?;
    let shared = payload["shared"].as_bool().ok_or(BAD)?;
    let archived = payload["archived"].as_bool().ok_or(BAD)?;
    let items = payload["items"].as_array().ok_or(BAD)?;
    if !(1..=30).contains(&items.len()) {
        return Err(BAD);
    }
    for item in items {
        only(item, &["title", "days"])?;
        title(&item["title"])?;
        if item["days"].as_u64().is_none_or(|days| days > 365) {
            return Err(BAD);
        }
    }
    if shared {
        sqlx::query("select id from private.plan_ops_actor where jobs")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let raw = payload["items"].to_string();
    if let Some(key) = key {
        let current: i32 = sqlx::query_scalar(
            "select version from private.plan_ops_workflow where id=$1::text::uuid for update",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        if current != version {
            return Err(STALE);
        }
        sqlx::query_scalar(crate::invoice_repository::business_activity::UPDATED_PLAN_OPS_WORKFLOW)
            .bind(name)
            .bind(shared)
            .bind(archived)
            .bind(raw)
            .bind(key)
            .bind(version)
            .bind(current.checked_add(1).ok_or(STALE)?)
            .fetch_optional(db)
            .await?
            .ok_or(STALE)
    } else {
        if version != 0 {
            return Err(STALE);
        }
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('work-template:'||auth.uid()::text,0))",
        )
        .execute(&mut *db)
        .await?;
        if sqlx::query("select owned from private.plan_ops_owned_templates offset 99 limit 1")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(ReadError::TooLarge);
        }
        Ok(sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_PLAN_OPS_WORKFLOW,
        )
        .bind(name)
        .bind(shared)
        .bind(archived)
        .bind(raw)
        .fetch_one(db)
        .await?)
    }
}
async fn write(
    db: &mut PgConnection,
    kind: &str,
    key: Option<&str>,
    record: Record,
    patch: Value,
) -> Result<String> {
    let org = &record.values["organisation_id"];
    let version = record.version;
    match kind {
        "training_venue" => {
            let payload = directory(&record, &patch, true)?;
            let result=call(db,"save_training_venue",json!({"p_organisation_id":org,"p_venue_id":key,"p_expected_revision":version,"p_payload":payload})).await?;
            id(result.as_str().ok_or(INVALID)?)
        }
        "training_delivery" => {
            let payload = delivery(&record.private, &patch)?;
            call(
                db,
                "save_training_delivery",
                json!({"p_course_run_id":key,"p_expected_revision":version,"p_payload":payload}),
            )
            .await?;
            Ok(key.ok_or(BAD)?.to_owned())
        }
        "company_dispatch_settings" => {
            only(&patch, &["contact_id"])?;
            let contact = match patch.get("contact_id") {
                Some(Value::Null) => None,
                Some(Value::String(s)) => Some(id(s)?),
                _ => return Err(BAD),
            };
            call(
                db,
                "save_company_dispatch_settings",
                json!({"p_organisation_id":key,"p_contact_id":contact,"p_new_contact":null}),
            )
            .await?;
            Ok(key.ok_or(BAD)?.to_owned())
        }
        "training_operational_preset" => {
            let payload = directory(&record, &patch, false)?;
            let result=call(db,"save_training_operational_preset",json!({"p_organisation_id":org,"p_preset_id":key,"p_expected_revision":version,"p_payload":payload})).await?;
            id(result["id"].as_str().ok_or(INVALID)?)
        }
        "work_template" => {
            save_template(
                db,
                key,
                version.ok_or(INVALID)?,
                overlay(record.values, &patch)?,
            )
            .await
        }
        _ => Err(BAD),
    }
}
pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    let courses: bool = sqlx::query_scalar("select courses from private.plan_ops_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let kind = op.kind;
    let create = op.action == "create";
    let read = op.action == "read";
    let archive = op.action == "archive";
    if !matches!(op.action, "create" | "read" | "update" | "archive")
        || !matches!(
            kind,
            "training_venue"
                | "training_delivery"
                | "training_operational_preset"
                | "company_dispatch_settings"
                | "work_template"
        )
        || create != op.id.is_none()
        || ((read || create) && op.revision.is_some())
        || ((create || archive)
            && matches!(kind, "training_delivery" | "company_dispatch_settings"))
        || op
            .values
            .as_object()
            .is_none_or(|m| m.is_empty() != (read || archive))
    {
        return Err(BAD);
    }
    if !courses
        && matches!(
            kind,
            "training_venue" | "training_delivery" | "training_operational_preset"
        )
    {
        return Err(DENIED);
    }
    let key = op.id.map(id).transpose()?;
    let current = if let Some(key) = key.as_deref() {
        let current = load(db, kind, key, op.action == "update").await?;
        if read {
            return Ok(current.receipt(kind, key));
        }
        if op.revision != Some(current.revision(kind, key).as_str()) {
            return Err(STALE);
        }
        current
    } else {
        empty(db, kind, &op.values).await?
    };
    let patch = match (archive, kind) {
        (true, "training_venue") => json!({"archived":true,"is_default":false}),
        (true, _) => json!({"archived":true}),
        _ => op.values,
    };
    let saved = write(db, kind, key.as_deref(), current, patch).await?;
    // Never expose a native receipt with private contact or meeting data.
    Ok(load(db, kind, &saved, false).await?.receipt(kind, &saved))
}
