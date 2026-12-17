//! Resolve only portable locations and session boundaries. Imported meeting
//! access is never trusted and cannot be smuggled in via a config extension.
use super::*;
use crate::invoice_repository::period::stamp;
use crate::invoice_repository::training::{
    delivery_plan::{Plan, apply},
    venues,
};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delivery {
    defaults: Value,
    overrides_enabled: bool,
    #[serde(default)]
    overrides: Vec<Override>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Override {
    starts_at: String,
    ends_at: String,
    config: Value,
}
fn config(raw: &Value, directory: &[Value], mode: Option<&str>) -> Result<Value> {
    let mut fields = raw.as_object().ok_or(BAD)?.clone();
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "mode" | "meeting_platform" | "venue_name"))
    {
        return Err(BAD);
    }
    if let Some(mode) = mode {
        fields.entry("mode").or_insert(json!(mode));
    }
    if let Some(value) = fields.remove("venue_name") {
        let key = if value.is_null() {
            Value::Null
        } else {
            let name = value.as_str().ok_or(BAD)?.trim();
            if name.chars().count() > 160 || !exchange::portable::location(name) {
                return Err(BAD);
            }
            let mut matching = directory.iter().filter(|row| {
                row["archived_at"].is_null()
                    && row["details"]["name"]
                        .as_str()
                        .is_some_and(|s| s.trim() == name)
            });
            let (Some(row), None) = (matching.next(), matching.next()) else {
                return Err(BAD);
            };
            row["id"].clone()
        };
        fields.insert("venue_id".into(), key);
    }
    Ok(Value::Object(fields))
}

fn time(s: &str) -> Result<i64> {
    let raw = import_orders::package::instant(&json!(s), false)?;
    Ok(raw
        .parse::<jiff::Timestamp>()
        .map_err(|_| BAD)?
        .as_microsecond())
}
pub(super) async fn save(
    db: &mut PgConnection,
    company: Option<&str>,
    run: &str,
    data: &Value,
) -> Result<()> {
    if data["delivery"].is_null() {
        return Ok(());
    }
    let input: Delivery = serde_json::from_value(data["delivery"].clone()).map_err(|_| BAD)?;
    if input.overrides.len() > 60 {
        return Err(BAD);
    }
    let directory = match company {
        Some(id) => venues::locations(db, id).await?,
        None => vec![],
    };
    let defaults = config(
        &input.defaults,
        &directory,
        Some(data["delivery_type"].as_str().ok_or(BAD)?),
    )?;
    let mut overrides = BTreeMap::new();
    if !input.overrides.is_empty() {
        let slots =
            crate::invoice_repository::projection_dao::plan_cat_sessions_for_course_run_id(run)
                .record_all::<(String, String, String)>(&mut *db)
                .await?;
        let mut by_time = BTreeMap::new();
        for (id, a, b) in slots {
            if by_time
                .insert(
                    (stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond()),
                    id,
                )
                .is_some()
            {
                return Err(BAD);
            }
        }
        for item in &input.overrides {
            let key = (
                time(&item.starts_at).map_err(|_| BAD)?,
                time(&item.ends_at).map_err(|_| BAD)?,
            );
            let id = by_time.remove(&key).ok_or(BAD)?;
            overrides.insert(id, config(&item.config, &directory, None)?);
        }
    }
    let plan = Plan {
        defaults,
        overrides,
        overrides_enabled: input.overrides_enabled,
    };
    apply(db, run, 0, plan, true).await.map(|_| ())
}
