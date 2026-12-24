//! Preferences describe a teacher's availability. They are never additional
//! prerequisites for booking an assignment.
use super::*;
use crate::invoice_repository::single_capacity::SourceExt as _;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveLecturerMatchingPreferencesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    p_expected_version: i32,
    p_payload: Preferences,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "LecturerMatchingPreferencesPayload")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preferences {
    delivery_formats: Vec<String>,
    teaching_languages: Vec<String>,
    teaching_days: Vec<i16>,
    teaching_start: Option<String>,
    teaching_end: Option<String>,
    urgent_cover: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveJobMatchingRequirementsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    p_job_id: String,
    p_expected_version: i32,
    p_payload: Requirements,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_admin_override: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobMatchingRequirementsPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Requirements {
    qualification_topics: Vec<String>,
    teaching_languages: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    document_evidence_required: bool,
}

fn unique<T: Ord>(mut values: Vec<T>) -> Vec<T> {
    values.sort_unstable();
    values.dedup();
    values
}
fn languages(values: Vec<String>) -> Result<Vec<String>> {
    if values.len() > 12
        || values
            .iter()
            .any(|v| !(2..=3).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_lowercase()))
    {
        return Err(BAD);
    }
    Ok(unique(values))
}
fn clock(v: Option<String>) -> Result<Option<String>> {
    let Some(v) = v.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let [h1, h2, b':', m1, m2] = *v.as_bytes() else {
        return Err(BAD);
    };
    if ![h1, h2, m1, m2].iter().all(u8::is_ascii_digit) || [h1, h2] > *b"23" || m1 > b'5' {
        return Err(BAD);
    }
    Ok(Some(v))
}
async fn load(db: &mut PgConnection) -> Result<Value> {
    let Some((version, formats, languages, days, start, end, urgent)) =
        dao::preferences(db).await?
    else {
        return Ok(
            json!({"version":0,"delivery_formats":[],"teaching_languages":[],"teaching_days":[],"teaching_start":null,"teaching_end":null,"urgent_cover":false}),
        );
    };
    Ok(
        json!({"version":version,"delivery_formats":formats,"teaching_languages":languages,"teaching_days":days,
        "teaching_start":start,"teaching_end":end,"urgent_cover":urgent}),
    )
}

pub(super) async fn preferences(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Teacher, false).await?;
    load(db).await
}
pub(super) async fn change(db: &mut PgConnection, p: Change) -> Result<Value> {
    authorize(db, Scope::Teacher, true).await?;
    let input = p.p_payload;
    let start = clock(input.teaching_start)?;
    let end = clock(input.teaching_end)?;
    if start.is_some() != end.is_some()
        || start.is_some() && start >= end
        || input.delivery_formats.len() > 3
        || input
            .delivery_formats
            .iter()
            .any(|f| !matches!(f.as_str(), "online" | "onsite" | "hybrid"))
        || input.teaching_days.len() > 7
        || input.teaching_days.iter().any(|d| !(1..=7).contains(d))
    {
        return Err(BAD);
    }
    let languages = languages(input.teaching_languages)?;
    let prior = dao::lock_preferences(db).await?;
    if prior.unwrap_or_default() != p.p_expected_version {
        return Err(STALE);
    }
    let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let preferences = Preferences {
        delivery_formats: unique(input.delivery_formats),
        teaching_languages: languages,
        teaching_days: unique(input.teaching_days),
        teaching_start: start,
        teaching_end: end,
        urgent_cover: input.urgent_cover,
    };
    if !dao::write_preferences(db, prior.is_some(), next, preferences).await? {
        return Err(STALE);
    }
    load(db).await
}

async fn is_admin_or_owner(db: &mut PgConnection) -> Result<bool> {
    let roles: Vec<String> = crate::invoice_repository::projection_dao::reader_roles()
        .scalar_all(&mut *db)
        .await?;
    Ok(roles
        .iter()
        .any(|r| matches!(r.as_str(), "admin" | "owner")))
}

async fn job(db: &mut PgConnection, key: &str) -> Result<Value> {
    let (status, version, topics, languages, evidence) =
        dao::requirements(db, key).await?.ok_or(DENIED)?;
    let can_admin_override = matches!(
        status.as_str(),
        "draft" | "published" | "filled" | "archived"
    ) && is_admin_or_owner(db).await?;
    Ok(
        json!({"version":version,"can_edit":status=="draft","can_admin_override":can_admin_override,
        "qualification_topics":topics.unwrap_or_default(),"teaching_languages":languages.unwrap_or_default(),
        "document_evidence_required":evidence.unwrap_or_default()}),
    )
}

pub(super) async fn requirements(db: &mut PgConnection, p: Job) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    job(db, &id(&p.p_job_id)?).await
}
pub(in crate::invoice_repository) async fn edit(db: &mut PgConnection, p: Edit) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let admin_override = if p.p_admin_override {
        if is_admin_or_owner(db).await? {
            true
        } else {
            return Err(DENIED);
        }
    } else {
        false
    };
    let key = id(&p.p_job_id)?;
    let version = dao::lock_job(db, &key).await?.ok_or(DENIED)?;
    let (status, _, _, _, _) = dao::requirements(db, &key).await?.ok_or(DENIED)?;
    let allowed_status = status == "draft"
        || (admin_override && matches!(status.as_str(), "published" | "filled" | "archived"));
    if !allowed_status {
        return Err(DENIED);
    }
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let r = p.p_payload;
    if r.qualification_topics.len() > 20
        || r.document_evidence_required && r.qualification_topics.is_empty()
    {
        return Err(BAD);
    }
    let topics = unique(
        r.qualification_topics
            .iter()
            .map(|t| id(t))
            .collect::<Result<Vec<_>>>()?,
    );
    let languages = languages(r.teaching_languages)?;
    if !topics.is_empty() && dao::count_topics(db, &topics).await? != topics.len() {
        return Err(BAD);
    }
    dao::write_requirements(db, &key, &topics, &languages, r.document_evidence_required).await?;
    let next = version.checked_add(1).ok_or(STALE)?;
    let capacity = crate::invoice_repository::single_capacity::Source::Match
        .capacity(db, &key)
        .await?;
    let saved = dao::save_version(db, &key, next, version, capacity)
        .await?
        .ok_or(STALE)?;
    if saved != next {
        return Err(STALE);
    }
    let mut details = json!({"qualification_topics":topics,"teaching_languages":languages,"document_evidence_required":r.document_evidence_required});
    if admin_override && status != "draft" {
        details["admin_override"] = json!(true);
    }
    dao::audit(db, &key, &details).await?;
    job(db, &key).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_edit_admin_override_defaults_false_and_accepts_true() {
        let base = json!({
            "p_job_id": "00000000-0000-0000-0000-000000000001",
            "p_expected_version": 1,
            "p_payload": {
                "qualification_topics": [],
                "teaching_languages": ["en"]
            }
        });
        let default_input: Edit = serde_json::from_value(base.clone()).unwrap();
        assert!(!default_input.p_admin_override);
        let mut with_override = base;
        with_override["p_admin_override"] = json!(true);
        let override_input: Edit = serde_json::from_value(with_override).unwrap();
        assert!(override_input.p_admin_override);
    }
}
