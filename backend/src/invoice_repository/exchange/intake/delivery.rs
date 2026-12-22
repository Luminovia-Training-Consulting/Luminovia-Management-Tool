//! Resolve only portable locations and session boundaries. Imported meeting
//! access is never trusted and cannot be smuggled in via a config extension.
use super::{Deserialize, Failure, Import, PgConnection, Result, Value, json, stamp, time};
use crate::invoice_repository::training::{
    delivery_plan::{Plan, apply},
    venues,
};
use std::collections::BTreeMap;

const CONFIG: Failure = Failure::Invalid("course_json_delivery_config_invalid");
const SLOT: Failure = Failure::Invalid("course_json_delivery_session_invalid");
const PLACE: Failure = Failure::Invalid("course_json_delivery_venue_unavailable");

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonDelivery"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Delivery {
    defaults: Value,
    overrides_enabled: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Vec<Override>>", optional))]
    overrides: Vec<Override>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonDeliveryOverride"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Override {
    starts_at: String,
    ends_at: String,
    config: Value,
}
fn config(raw: &Value, directory: &[Value], mode: Option<&str>) -> Result<Value> {
    let mut fields = raw.as_object().ok_or(CONFIG)?.clone();
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "mode" | "meeting_platform" | "venue_name"))
    {
        return Err(CONFIG);
    }
    if let Some(mode) = mode {
        fields.entry("mode").or_insert(json!(mode));
    }
    if let Some(value) = fields.remove("venue_name") {
        let key = if value.is_null() {
            Value::Null
        } else {
            let name = value.as_str().ok_or(CONFIG)?.trim();
            if name.chars().count() > 160 || !super::super::portable::location(name) {
                return Err(CONFIG);
            }
            let mut matching = directory.iter().filter(|row| {
                row["archived_at"].is_null()
                    && row["details"]["name"]
                        .as_str()
                        .is_some_and(|s| s.trim() == name)
            });
            let (Some(row), None) = (matching.next(), matching.next()) else {
                return Err(PLACE);
            };
            row["id"].clone()
        };
        fields.insert("venue_id".into(), key);
    }
    Ok(Value::Object(fields))
}

impl Import {
    pub(super) async fn delivery(&self, db: &mut PgConnection, run: &str) -> Result<()> {
        let Some(input) = &self.data.run.delivery else {
            return Ok(());
        };
        if input.overrides.len() > 60 {
            return Err(SLOT);
        }
        let directory = venues::locations(db, &self.company).await?;
        let defaults = config(
            &input.defaults,
            &directory,
            Some(&self.data.run.delivery_type),
        )?;
        let mut overrides = BTreeMap::new();
        if !input.overrides.is_empty() {
            let slots =
                crate::invoice_repository::projection_dao::import_sessions_for_course_run_id(run)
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
                    return Err(SLOT);
                }
            }
            for item in &input.overrides {
                let key = (
                    time(&item.starts_at).map_err(|_| SLOT)?,
                    time(&item.ends_at).map_err(|_| SLOT)?,
                );
                let id = by_time.remove(&key).ok_or(SLOT)?;
                overrides.insert(id, config(&item.config, &directory, None)?);
            }
        }
        let plan = Plan {
            defaults,
            overrides,
            overrides_enabled: input.overrides_enabled,
        };
        apply(db, run, 0, plan, true).await.map_err(|e| match e {
            super::ReadError::BadRequest => CONFIG,
            _ => Failure::Storage(e),
        })
    }
}
