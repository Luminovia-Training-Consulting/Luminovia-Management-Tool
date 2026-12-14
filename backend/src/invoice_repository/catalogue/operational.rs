//! Reusable company defaults. Validate again at selection time because a
//! previously saved venue or contact can have been archived in the meantime.
use super::*;
use crate::invoice_repository::{
    records::instant,
    training::{delivery_plan, venues},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_organisation_id: String,
    p_preset_id: Option<String>,
    p_expected_revision: i32,
    p_payload: Payload,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    name: String,
    archived: bool,
    config: Option<Value>,
}
fn clock(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b[0..2].iter().all(u8::is_ascii_digit)
        && b[3..5].iter().all(u8::is_ascii_digit)
        && &s[0..2] < "24"
        && &s[3..5] < "60"
}
async fn validate(db: &mut PgConnection, org: &str, config: &Value) -> Result<Option<String>> {
    if config.as_object().is_none_or(|o| o.len() != 5) {
        return Err(BAD);
    }
    let mut fields = Vec::new();
    for name in ["time_zone", "starts_at", "ends_at", "contact_id"] {
        fields.push(match config.get(name) {
            Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.as_str()),
            _ => return Err(BAD),
        });
    }
    if fields[0].is_some_and(|s| s.len() > 128 || TimeZone::get(s).is_err()) {
        return Err(BAD);
    }
    match (fields[1], fields[2]) {
        (Some(a), Some(b)) if clock(a) && clock(b) && a < b => {}
        (None, None) => {}
        _ => return Err(BAD),
    }
    let contact = fields[3].map(id).transpose()?;
    if let Some(key) = &contact {
        sqlx::query(
            "select id from private.operational_contacts where id=$1::text::uuid for share",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    }
    let delivery = config.get("delivery").ok_or(BAD)?;
    if !delivery.is_null() {
        if delivery.as_object().is_none_or(|o| {
            o.len() != 4
                || ![
                    "mode",
                    "venue_id",
                    "meeting_platform",
                    "teaching_instructions",
                ]
                .iter()
                .all(|k| o.contains_key(*k))
        }) || !delivery["teaching_instructions"].is_string()
        {
            return Err(BAD);
        }
        let locations = if delivery["venue_id"].is_string() {
            venues::locations(db, org).await?
        } else {
            vec![]
        };
        delivery_plan::resolve(delivery.clone(), &Value::Null, true, &locations)?;
    }
    Ok(contact)
}
async fn company(db: &mut PgConnection, org: &str, edit: bool) -> Result<()> {
    sqlx::query("select set_config('luminovia.preset_org',$1,true)")
        .bind(org)
        .execute(&mut *db)
        .await?;
    let sql = if edit {
        "select id from private.operational_company for no key update"
    } else {
        "select id from private.operational_company for share"
    };
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn current(db: &mut PgConnection, key: &str, expected: i32, edit: bool) -> Result<Value> {
    let sql = if edit {
        "select revision,config::text,archived_at is not null archived from private.operational_presets where id=$1::text::uuid for update"
    } else {
        "select revision,config::text,archived_at is not null archived from private.operational_presets where id=$1::text::uuid for share"
    };
    let (version, data, archived): (i32, String, bool) = sqlx::query_as(sql)
        .bind(key)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    if version != expected || archived {
        return Err(STALE);
    }
    serde_json::from_str(&data).map_err(|_| INVALID)
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let org = id(&p.p_organisation_id)?;
    let key = p.p_preset_id.as_deref().map(id).transpose()?;
    let version = p.p_expected_revision;
    let name = p.p_payload.name.trim();
    let archive = p.p_payload.archived;
    if name.is_empty()
        || name.chars().count() > 120
        || name.contains('\0')
        || version < 0
        || key.is_none() && (archive || version != 0)
    {
        return Err(BAD);
    }
    let next = version.checked_add(1).ok_or(BAD)?;
    company(db, &org, true).await?;
    if let Some(target) = &key {
        current(db, target, version, true).await?;
    }
    let target = if archive {
        let target = key.ok_or(BAD)?;
        let action_at = jiff::Timestamp::now().to_string();
        sqlx::query("update private.operational_presets set archived_at=$3::text::timestamptz,revision=$2 where id=$1::text::uuid returning id").bind(&target).bind(next).bind(&action_at).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        target
    } else {
        let config = p.p_payload.config.ok_or(BAD)?;
        validate(db, &org, &config).await?;
        if let Some(target) = key {
            sqlx::query("update private.operational_presets set name=$2,config=$3::text::jsonb,revision=$4 where id=$1::text::uuid returning id")
 .bind(&target).bind(name).bind(config.to_string()).bind(next).fetch_optional(&mut *db).await?.ok_or(STALE)?;
            target
        } else {
            if sqlx::query(
                "select id from private.operational_presets where archived_at is null limit 100",
            )
            .fetch_all(&mut *db)
            .await?
            .len()
                >= 100
            {
                return Err(ReadError::TooLarge);
            }
            sqlx::query_scalar("insert into private.operational_presets(organisation_id,name,config) values($1::text::uuid,$2,$3::text::jsonb) returning id::text").bind(&org).bind(name).bind(config.to_string()).fetch_one(&mut *db).await?
        }
    };
    let r=sqlx::query("select name,config::text,revision,archived_at::text from private.operational_presets where id=$1::text::uuid").bind(&target).fetch_one(db).await?;
    Ok(
        json!({"id":target,"name":text(&r,"name")?,"config":serde_json::from_str::<Value>(text(&r,"config")?).map_err(|_|INVALID)?,
 "revision":r.try_get::<i32,_>("revision")?,"archived_at":r.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?}),
    )
}
pub(super) async fn apply(
    db: &mut PgConnection,
    org: &str,
    run: &str,
    mode: &str,
    selection: &Value,
) -> Result<()> {
    use crate::invoice_repository::training::delivery_plan::{Plan, apply};
    fields(selection, &["id", "revision", "apply_delivery"])?;
    let key = optional_id(selection, "id")?.ok_or(BAD)?;
    let expected = selection["revision"]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or(BAD)?;
    let delivery = selection["apply_delivery"].as_bool().ok_or(BAD)?;
    company(db, org, false).await?;
    let config = current(db, &key, expected, false).await?;
    if let Some(contact) = validate(db, org, &config).await? {
        sqlx::query(crate::invoice_repository::business_activity::CREATED_OPERATIONAL_WORKSPACE)
            .bind(run)
            .bind(contact)
            .execute(&mut *db)
            .await?;
    }
    if delivery && config["delivery"].is_object() {
        if (config["delivery"]["mode"] == "onsite") != (mode == "onsite") {
            return Err(BAD);
        }
        apply(
            db,
            run,
            0,
            Plan {
                defaults: config["delivery"].clone(),
                overrides_enabled: false,
                overrides: Default::default(),
            },
            false,
        )
        .await?;
    }
    Ok(())
}
