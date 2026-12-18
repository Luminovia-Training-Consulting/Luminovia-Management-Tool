use super::*;
use luminovia_backend::hex::is_lower_hex;
use std::collections::BTreeSet;

fn exact(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == keys.len() && keys.iter().all(|k| m.contains_key(*k)))
}
fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?.as_str()
}
fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}
fn activity_id(value: &Value, kind: &str) -> bool {
    let Some(id) = text(value, "id")
        .and_then(|s| s.strip_prefix("https://luminovia.org/xapi/activities/course/"))
    else {
        return false;
    };
    let positive =
        |s: &str| !s.is_empty() && !s.starts_with('0') && s.bytes().all(|c| c.is_ascii_digit());
    let mut path = id.split('/');
    if !path.next().is_some_and(|s| is_lower_hex(s, 64)) {
        return false;
    }
    let valid = match kind {
        "attempted" => path.next() == Some("quiz") && path.next().is_some_and(positive),
        "answered" => {
            path.next() == Some("quiz")
                && path.next().is_some_and(positive)
                && path.next() == Some("h5p")
                && path
                    .next()
                    .is_some_and(|s| positive(s) && s.parse::<u8>().is_ok_and(|n| n <= 20))
        }
        "completed" => match path.next() {
            None => true,
            Some("h5p" | "scorm") => path.next().is_some_and(|s| is_lower_hex(s, 64)),
            _ => false,
        },
        "scored" => match path.next() {
            Some("weighted-grade") => true,
            Some("text-exam") => path.next().is_some_and(positive),
            _ => false,
        },
        _ => false,
    };
    valid && path.next().is_none()
}
fn activity(v: &Value, kind: &str) -> bool {
    exact(v, &["objectType", "id"])
        && text(v, "objectType") == Some("Activity")
        && activity_id(v, kind)
}
fn score(v: &Value, integer: bool) -> bool {
    if !exact(v, &["scaled", "raw", "min", "max"])
        || v.get("min").and_then(Value::as_i64) != Some(0)
        || v.get("max").and_then(Value::as_i64) != Some(100)
    {
        return false;
    }
    let (Some(s), Some(r)) = (num(&v["scaled"]), num(&v["raw"])) else {
        return false;
    };
    s >= 0.0 && s <= 1.0 && r >= 0.0 && r <= 100.0 && (!integer || r.fract() == 0.0)
}
fn scored(v: &Value, integer: bool) -> bool {
    exact(v, &["score", "success"]) && score(&v["score"], integer) && v["success"].is_boolean()
}
fn actor(v: &Value) -> bool {
    exact(v, &["objectType", "account"])
        && text(v, "objectType") == Some("Agent")
        && exact(&v["account"], &["homePage", "name"])
        && text(&v["account"], "homePage") == Some("https://luminovia.org")
        && text(&v["account"], "name").is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}
fn statement(v: &Value) -> bool {
    if !text(v, "id").is_some_and(uuid)
        || !text(v, "timestamp").is_some_and(|s| millis(s).is_ok())
        || !actor(&v["actor"])
        || !exact(&v["verb"], &["id"])
    {
        return false;
    }
    let Some(verb) = text(&v["verb"], "id") else {
        return false;
    };
    match verb {
        "http://adlnet.gov/expapi/verbs/attempted" => {
            exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                && activity(&v["object"], "attempted")
                && scored(&v["result"], true)
        }
        "http://adlnet.gov/expapi/verbs/answered" => {
            let o = &v["object"];
            let d = &o["definition"];
            let choices = d["choices"].as_array();
            exact(
                v,
                &[
                    "id",
                    "timestamp",
                    "actor",
                    "verb",
                    "object",
                    "result",
                    "context",
                ],
            ) && o.as_object().is_some_and(|m| {
                m.len() == 3
                    && m.contains_key("objectType")
                    && m.contains_key("id")
                    && m.contains_key("definition")
            }) && text(o, "objectType") == Some("Activity")
                && activity_id(o, "answered")
                && exact(d, &["type", "interactionType", "choices"])
                && text(d, "type") == Some("http://adlnet.gov/expapi/activities/cmi.interaction")
                && text(d, "interactionType") == Some("choice")
                && choices.is_some_and(|a| {
                    (2..=6).contains(&a.len())
                        && a.iter()
                            .all(|c| exact(c, &["id"]) && text(c, "id").is_some_and(choice))
                })
                && exact(&v["result"], &["completion", "response", "success"])
                && v["result"]["completion"] == true
                && v["result"]["success"].is_boolean()
                && text(&v["result"], "response").is_some_and(choice)
                && exact(&v["context"], &["contextActivities"])
                && exact(&v["context"]["contextActivities"], &["parent"])
                && v["context"]["contextActivities"]["parent"]
                    .as_array()
                    .is_some_and(|a| a.len() == 1 && activity(&a[0], "attempted"))
        }
        "http://adlnet.gov/expapi/verbs/completed" => {
            exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                && activity(&v["object"], "completed")
                && exact(&v["result"], &["completion"])
                && v["result"]["completion"] == true
        }
        "http://adlnet.gov/expapi/verbs/scored" => {
            exact(v, &["id", "timestamp", "actor", "verb", "object", "result"])
                && activity(&v["object"], "scored")
                && scored(&v["result"], false)
        }
        "http://adlnet.gov/expapi/verbs/voided" => {
            exact(v, &["id", "timestamp", "actor", "verb", "object"])
                && exact(&v["object"], &["objectType", "id"])
                && text(&v["object"], "objectType") == Some("StatementRef")
                && text(&v["object"], "id").is_some_and(uuid)
        }
        _ => false,
    }
}
fn choice(s: &str) -> bool {
    matches!(
        s,
        "choice-1" | "choice-2" | "choice-3" | "choice-4" | "choice-5" | "choice-6"
    )
}

pub(super) fn validate(archive: &Value) -> Result<()> {
    if !exact(archive, &["profile", "xapi_version", "statements"])
        || text(archive, "profile") != Some("luminovia-lms-1")
        || text(archive, "xapi_version") != Some("1.0.3")
    {
        return Err(());
    }
    let rows = archive["statements"].as_array().ok_or(())?;
    if rows.len() > 2000 {
        return Err(());
    }
    let mut ids = BTreeSet::new();
    for row in rows {
        if !statement(row) || !ids.insert(text(row, "id").ok_or(())?) {
            return Err(());
        }
    }
    Ok(())
}
