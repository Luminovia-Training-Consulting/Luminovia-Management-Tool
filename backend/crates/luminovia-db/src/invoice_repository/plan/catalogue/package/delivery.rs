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
// Both an active linked offer and a published run require complete delivery.
// The portable format deliberately omits access credentials. Resolve the
// effective session modes first, so staff can save such packages as drafts.
pub(super) fn requires_meeting(run: &Value) -> bool {
    let delivery = &run["delivery"];
    if !delivery.is_object() {
        return false;
    }
    let online = |mode: &Value| matches!(mode.as_str(), Some("online" | "hybrid"));
    let default = delivery["defaults"]
        .get("mode")
        .unwrap_or(&run["delivery_type"]);
    let changes = delivery["overrides"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if delivery["overrides_enabled"] != true {
        return online(default);
    }
    let count = run["sessions"].as_array().map_or(0, Vec::len);
    (changes.len() < count && online(default))
        || changes
            .iter()
            .any(|entry| online(entry["config"].get("mode").unwrap_or(default)))
}

fn publishes_run(offer: &Value) -> bool {
    offer["publication"] == "recorded"
}

pub(super) async fn save(
    db: &mut PgConnection,
    company: Option<&str>,
    run: &str,
    data: &Value,
    offer: &Value,
) -> Result<()> {
    if data["delivery"].is_null() {
        return Ok(());
    }
    let input: Delivery = serde_json::from_value(data["delivery"].clone()).map_err(|_| BAD)?;
    if input.overrides.len() > 60 {
        return Err(BAD);
    }
    let needs_venue = std::iter::once(&input.defaults)
        .chain(input.overrides.iter().map(|item| &item.config))
        .any(|fields| fields["venue_name"].is_string());
    let directory = match company {
        Some(id) if needs_venue => venues::locations(db, id).await?,
        _ => vec![],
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
    apply(db, run, 0, plan, publishes_run(offer)).await
}

#[test]
fn delivery_preflight_respects_disabled_and_partial_session_overrides() {
    let mut run = json!({"delivery_type":"online","sessions":[{},{}]});
    assert!(!requires_meeting(&run));
    run["delivery"] = json!({"defaults":{"meeting_platform":"teams"},"overrides_enabled":true,"overrides":[{"config":{"mode":"onsite"}}]});
    assert!(requires_meeting(&run));
    run["delivery"]["overrides"]
        .as_array_mut()
        .unwrap()
        .push(json!({"config":{"mode":"onsite"}}));
    assert!(!requires_meeting(&run));
    run["delivery"]["overrides_enabled"] = json!(false);
    assert!(requires_meeting(&run));
    run["delivery"]["defaults"]["mode"] = json!("onsite");
    run["delivery"]["overrides"][1]["config"]["mode"] = json!("hybrid");
    assert!(!requires_meeting(&run));
    run["delivery"]["overrides_enabled"] = json!(true);
    assert!(requires_meeting(&run));
}

#[test]
fn portable_drafts_keep_platform_without_importing_meeting_secrets() {
    let source = json!({"mode": "online", "meeting_platform": "teams"});
    assert_eq!(config(&source, &[], Some("online")).unwrap(), source);
    for field in ["meeting_url", "meeting_id", "meeting_access", "venue_id"] {
        let mut invalid = source.clone();
        invalid[field] = json!("private");
        assert!(config(&invalid, &[], Some("online")).is_err());
    }
    assert!(!publishes_run(&Value::Null));
    for state in ["draft", "published"] {
        assert!(!publishes_run(&json!({"publication":state})));
    }
    assert!(publishes_run(&json!({"publication":"recorded"})));
}
