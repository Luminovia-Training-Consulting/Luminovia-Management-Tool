//! Course content and interactive learning packages share a course-scoped
//! actor. A standard licence permits practice and static lessons only.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    canonical::canonical,
    parse_uuid_bytes,
    period::{bounded, utc},
    records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
pub(super) mod catalogue;
pub(crate) mod curriculum;
mod draft_dao;
pub(crate) mod packages;
mod review_dao;
pub(crate) mod runtime;
mod runtime_dao;
mod studio;
pub(super) mod validate {
    //! Strict curriculum format, including nested editor documents. Validate
    //! archived content too because a later revision may republish it.
    use super::*;

    pub(super) const CONTENT_BYTES: usize = 500_000;
    pub(super) const MODULES: usize = 40;
    pub(super) const LESSONS: usize = 100;
    pub(super) const MATERIALS: usize = 12;

    fn array(v: &Value, max: usize) -> Result<&[Value]> {
        v.as_array()
            .filter(|items| items.len() <= max)
            .map(Vec::as_slice)
            .ok_or(BAD)
    }
    fn short(v: &Value, key: &str, max: usize) -> Result<()> {
        check(str_key(v, key)?.chars().count() <= max)
    }
    fn identity(v: &Value, seen: &mut BTreeSet<String>) -> Result<()> {
        let key = id(str_key(v, "id")?)?;
        check(
            seen.insert(key)
                && v.get("archived").is_none_or(Value::is_boolean)
                && (1..=150).contains(&str_key(v, "title")?.trim_matches(' ').chars().count()),
        )
    }
    pub(in crate::invoice_repository) fn curriculum(v: &Value) -> Result<()> {
        keys(v, &["modules"])?;
        check(canonical(v).len() <= CONTENT_BYTES)?;
        let mut seen = BTreeSet::new();
        for m in array(&v["modules"], MODULES)? {
            keys(m, &["id", "title", "description", "lessons", "archived"])?;
            identity(m, &mut seen)?;
            short(m, "description", 1000)?;
            for l in array(&m["lessons"], LESSONS)? {
                keys(
                    l,
                    &[
                        "id",
                        "title",
                        "objectives",
                        "duration_minutes",
                        "body",
                        "archived",
                        "material_ids",
                        "blocks",
                        "advanced_blocks",
                        "drip",
                    ],
                )?;
                identity(l, &mut seen)?;
                short(l, "objectives", 1000)?;
                check(l["duration_minutes"].as_u64().is_some_and(|n| n <= 1440))?;
                if let Some(refs) = l.get("material_ids") {
                    let mut ids = BTreeSet::new();
                    for item in array(refs, MATERIALS)? {
                        let key = item.as_str().ok_or(BAD)?;
                        check(id(key)? == key && ids.insert(key))?;
                    }
                }
                if let Some(blocks) = l.get("blocks") {
                    validate_blocks(blocks)?;
                }
                if let Some(advanced) = l.get("advanced_blocks") {
                    validate_advanced_blocks(advanced)?;
                }
                if let Some(drip) = l.get("drip") {
                    validate_drip(drip)?;
                }
                let body = &l["body"];
                keys(body, &["type", "content"])?;
                check(
                    body["type"] == "doc"
                        && body["content"].is_array()
                        && canonical(body).len() <= 200000,
                )?;
                node(body, 0)?;
            }
        }
        Ok(())
    }

    fn validate_blocks(v: &Value) -> Result<()> {
        let mut ids = BTreeSet::new();
        for block in array(v, 12)? {
            keys(block, &["id", "kind", "title", "text", "answer"])?;
            let key = str_key(block, "id")?;
            check(id(key)? == key && ids.insert(key))?;
            check(matches!(
                str_key(block, "kind")?,
                "note" | "practice" | "checklist"
            ))?;
            short(block, "title", 120)?;
            short(block, "text", 4000)?;
            if block.get("answer").is_some() {
                check(block["kind"] == "practice")?;
                short(block, "answer", 4000)?;
            }
        }
        Ok(())
    }

    fn safe_video_url(raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return true;
        }
        if trimmed.len() > 2048
            || trimmed
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("%2e%2e") || lower.contains("%5c") {
            return false;
        }
        if trimmed.starts_with('/') {
            if trimmed.starts_with("//") {
                return false;
            }
            let path_only = trimmed.split(['?', '#']).next().unwrap_or("");
            return !path_only.split('/').any(|seg| seg == "..");
        }
        let (scheme, rest) = if let Some(rest) = trimmed
            .get(..8)
            .filter(|p| p.eq_ignore_ascii_case("https://"))
            .and_then(|_| trimmed.get(8..))
        {
            ("https", rest)
        } else if let Some(rest) = trimmed
            .get(..7)
            .filter(|p| p.eq_ignore_ascii_case("http://"))
            .and_then(|_| trimmed.get(7..))
        {
            ("http", rest)
        } else {
            return false;
        };
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        let path_part = &rest[authority_end..];
        let path_only = path_part.split(['?', '#']).next().unwrap_or("");
        if path_only.split('/').any(|seg| seg == "..") {
            return false;
        }
        if scheme == "https" {
            return true;
        }
        let host = if let Some(after) = authority.strip_prefix('[') {
            let Some(end) = after.find(']') else {
                return false;
            };
            &authority[..=end + 1]
        } else {
            authority.split(':').next().unwrap_or("")
        };
        matches!(
            host.to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "[::1]"
        )
    }

    fn validate_advanced_blocks(v: &Value) -> Result<()> {
        let mut ids = BTreeSet::new();
        for block in array(v, 12)? {
            keys(
                block,
                &["id", "kind", "title", "text", "url", "duration_seconds"],
            )?;
            let key = str_key(block, "id")?;
            check(id(key)? == key && ids.insert(key))?;
            let kind = str_key(block, "kind")?;
            check(matches!(
                kind,
                "note" | "practice" | "checklist" | "video" | "callout"
            ))?;
            short(block, "title", 120)?;
            short(block, "text", 4000)?;
            if let Some(url) = block.get("url") {
                check(kind == "video")?;
                match url {
                    Value::Null => {}
                    Value::String(s) => check(!s.contains('\0') && safe_video_url(s))?,
                    _ => return Err(BAD),
                }
            }
            if let Some(duration) = block.get("duration_seconds") {
                check(kind == "video")?;
                match duration {
                    Value::Null => {}
                    Value::Number(n) => {
                        let ok = n.as_u64().is_some_and(|secs| secs <= 86_400)
                            || n.as_f64().is_some_and(|secs| {
                                secs.is_finite() && (0.0..=86_400.0).contains(&secs)
                            });
                        check(ok)?;
                    }
                    _ => return Err(BAD),
                }
            }
        }
        Ok(())
    }

    fn valid_unlock_at(raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return true;
        }
        if trimmed.len() > 64 || trimmed.contains('\0') {
            return false;
        }
        if trimmed.parse::<jiff::civil::Date>().is_ok() {
            return true;
        }
        trimmed.parse::<jiff::Timestamp>().is_ok()
    }

    fn validate_drip(v: &Value) -> Result<()> {
        if v.is_null() {
            return Ok(());
        }
        keys(
            v,
            &[
                "unlock_at",
                "days_after_enrolment",
                "prerequisite_lesson_id",
            ],
        )?;
        if let Some(unlock_at) = v.get("unlock_at") {
            match unlock_at {
                Value::Null => {}
                Value::String(s) => check(valid_unlock_at(s))?,
                _ => return Err(BAD),
            }
        }
        if let Some(days) = v.get("days_after_enrolment") {
            match days {
                Value::Null => {}
                Value::Number(n) => {
                    let ok = n.as_u64().is_some_and(|d| d <= 3650)
                        || n.as_f64()
                            .is_some_and(|d| d.is_finite() && (0.0..=3650.0).contains(&d));
                    check(ok)?;
                }
                _ => return Err(BAD),
            }
        }
        if let Some(prereq) = v.get("prerequisite_lesson_id") {
            match prereq {
                Value::Null => {}
                Value::String(s) => {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        check(!trimmed.contains('\0'))?;
                        id(trimmed)?;
                    }
                }
                _ => return Err(BAD),
            }
        }
        Ok(())
    }

    fn node(v: &Value, depth: usize) -> Result<()> {
        check(depth <= 16)?;
        keys(v, &["type", "content", "text", "attrs", "marks"])?;
        let kind = str_key(v, "type")?;
        if kind != "text" {
            check(v.get("text").is_none())?;
        }
        if !matches!(kind, "heading" | "codeBlock") {
            check(v.get("attrs").is_none())?;
        }
        match kind {
            "doc" | "paragraph" | "bulletList" | "orderedList" | "listItem" | "blockquote"
            | "hardBreak" | "horizontalRule" => {}
            "text" => short(v, "text", 20000)?,
            "heading" => {
                keys(&v["attrs"], &["level"])?;
                let level = &v["attrs"]["level"];
                check(
                    matches!(level.as_u64(), Some(1..=3))
                        || matches!(level.as_str(), Some("1" | "2" | "3")),
                )?;
            }
            "codeBlock" => {
                if let Some(attrs) = v.get("attrs") {
                    keys(attrs, &["language"])?;
                    if attrs.get("language").is_some() {
                        let lang = str_key(attrs, "language")?;
                        check(
                            lang.len() <= 30
                                && lang
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b)),
                        )?;
                    }
                }
            }
            _ => return Err(BAD),
        }
        if let Some(items) = v.get("content") {
            for child in items.as_array().ok_or(BAD)? {
                node(child, depth + 1)?;
            }
        }
        if let Some(marks) = v.get("marks") {
            for mark in marks.as_array().ok_or(BAD)? {
                validate_mark(mark)?;
            }
        }
        Ok(())
    }
    fn validate_mark(mark: &Value) -> Result<()> {
        keys(mark, &["type", "attrs"])?;
        match str_key(mark, "type")? {
            "bold" | "italic" | "strike" | "code" => check(mark.get("attrs").is_none()),
            "link" => {
                let attrs = &mark["attrs"];
                keys(attrs, &["href", "target", "rel"])?;
                let href = str_key(attrs, "href")?.to_ascii_lowercase();
                check(
                    !href
                        .chars()
                        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
                        && (href.starts_with("https://")
                            || href.starts_with("http://")
                            || (href.starts_with("mailto:") && href.len() > 7)
                            || (href.starts_with('/') && !href.starts_with("//")))
                        && attrs.get("target").is_none_or(|t| t == "_blank")
                        && attrs.get("rel").is_none_or(|t| t == "noopener noreferrer"),
                )
            }
            _ => Err(BAD),
        }
    }
}
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 MATERIALS_ROUTES,MaterialsRequest,materials;
 Studio(Run),"course_content_studio",false,studio::read;
 Content(curriculum::Change),"course_content_action",true,curriculum::apply;
 Catalogue(catalogue::Search),"course_curriculum_catalogue",false,catalogue::catalogue;
 H5p(Run),"course_h5p_packages",false,packages::h5p;
 Scorm(Run),"course_scorm_packages",false,packages::scorm;
 H5pAction(packages::ActionInput),"course_h5p_action",true,packages::h5p_action;
 ScormAction(packages::ActionInput),"course_scorm_action",true,packages::scorm_action;
 Read(runtime::Target),"read_course_scorm_runtime",false,runtime::read;
 Save(runtime::Save),"save_course_scorm_runtime",true,runtime::save;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseContentStudioInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Run {
    p_run_id: String,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn str_key<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().filter(|s| !s.contains('\0')).ok_or(BAD)
}
fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .is_some_and(|o| o.keys().all(|s| allowed.contains(&s.as_str())))
    {
        Ok(())
    } else {
        Err(BAD)
    }
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}

struct Access {
    run: String,
    actor: String,
    edition: String,
    staff: bool,
    manager: bool,
    learner: bool,
    premium: bool,
    writable: bool,
}
async fn access(db: &mut PgConnection, run: &str) -> Result<Access> {
    let run = id(run)?;
    local_context!(&mut *db, "materials_run" => &run).await?;
    let r = runtime_dao::access(db).await?;
    Ok(Access {
        run,
        actor: r.try_get("actor")?,
        edition: r.try_get("edition")?,
        staff: r.try_get("staff")?,
        manager: r.try_get("manager")?,
        learner: r.try_get("learner")?,
        premium: r.try_get("premium")?,
        writable: r.try_get("writable")?,
    })
}
async fn lock(db: &mut PgConnection, run: &str, runtime: bool) -> Result<Access> {
    let a = access(db, run).await?;
    if !a.writable || (runtime && !a.premium) {
        return Err(DENIED);
    }
    if a.edition != "internal" {
        crate::invoice_repository::row_dao::materials_lock_installation()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::materials_lock_run()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if a.edition == "internal" {
        crate::invoice_repository::row_dao::materials_lock_platform()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::materials_lock_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if runtime && a.edition == "internal" {
        crate::invoice_repository::row_dao::materials_lock_premium()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::materials_lock_account()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::materials_lock_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::materials_lock_roles()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::materials_lock_client()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::materials_lock_claims()
        .drain(&mut *db)
        .await?;
    let a = access(db, run).await?;
    if !a.writable || (runtime && !a.premium) {
        return Err(DENIED);
    }
    Ok(a)
}
async fn learner(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::materials_lock_learner()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn audit(db: &mut PgConnection, run: &str, action: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::MATERIALS_LOCK_AUDIT
        .record(db, action, run, &details)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOD_ID: &str = "11111111-1111-4111-8111-111111111111";
    const LES_ID: &str = "22222222-2222-4222-8222-222222222222";
    const BLK_ID: &str = "33333333-3333-4333-8333-333333333333";
    const BLK_ID_2: &str = "44444444-4444-4444-8444-444444444444";

    fn base_curriculum(extra_lesson_fields: Value) -> Value {
        let mut lesson = json!({
            "id": LES_ID,
            "title": "Lesson 1",
            "objectives": "Learn",
            "duration_minutes": 30,
            "body": { "type": "doc", "content": [] }
        });
        if let (Some(dst), Some(src)) = (lesson.as_object_mut(), extra_lesson_fields.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        json!({
            "modules": [{
                "id": MOD_ID,
                "title": "Module 1",
                "description": "",
                "lessons": [lesson]
            }]
        })
    }

    #[test]
    fn accepts_valid_advanced_blocks_and_drip() {
        let valid = base_curriculum(json!({
            "advanced_blocks": [
                {
                    "id": BLK_ID,
                    "kind": "video",
                    "title": "Intro video",
                    "text": "Watch this",
                    "url": "https://cdn.example.com/intro.mp4",
                    "duration_seconds": 180
                },
                {
                    "id": BLK_ID_2,
                    "kind": "callout",
                    "title": "Tip",
                    "text": "Remember this"
                }
            ],
            "drip": {
                "unlock_at": "2027-01-15",
                "days_after_enrolment": 7,
                "prerequisite_lesson_id": MOD_ID
            }
        }));
        assert!(validate::curriculum(&valid).is_ok());

        let empty_video_and_relative = base_curriculum(json!({
            "advanced_blocks": [
                {
                    "id": BLK_ID,
                    "kind": "video",
                    "title": "Local clip",
                    "text": "",
                    "url": "/media/clip.mp4",
                    "duration_seconds": null
                },
                {
                    "id": BLK_ID_2,
                    "kind": "video",
                    "title": "Draft clip",
                    "text": "",
                    "url": "",
                    "duration_seconds": 0
                }
            ],
            "drip": {
                "unlock_at": "2027-01-15T09:00:00Z",
                "days_after_enrolment": null,
                "prerequisite_lesson_id": null
            }
        }));
        assert!(validate::curriculum(&empty_video_and_relative).is_ok());
        assert!(validate::curriculum(&base_curriculum(json!({ "drip": null }))).is_ok());
    }

    #[test]
    fn rejects_invalid_advanced_blocks_and_drip() {
        let bad_urls = [
            "javascript:alert(1)",
            "http://evil.example/video.mp4",
            "//evil.example/video.mp4",
            "/media/../secret.mp4",
            "https://user:pass@cdn.example.com/v.mp4",
            "https://cdn.example.com/%2e%2e/v.mp4",
        ];
        for url in bad_urls {
            let doc = base_curriculum(json!({
                "advanced_blocks": [{
                    "id": BLK_ID,
                    "kind": "video",
                    "title": "Bad",
                    "text": "",
                    "url": url
                }]
            }));
            assert!(
                validate::curriculum(&doc).is_err(),
                "expected reject for {url}"
            );
        }

        // url on non-video block
        let non_video_url = base_curriculum(json!({
            "advanced_blocks": [{
                "id": BLK_ID,
                "kind": "callout",
                "title": "Bad",
                "text": "",
                "url": "https://cdn.example.com/v.mp4"
            }]
        }));
        assert!(validate::curriculum(&non_video_url).is_err());

        // unknown field and invalid duration
        let unknown_key = base_curriculum(json!({
            "advanced_blocks": [{
                "id": BLK_ID,
                "kind": "callout",
                "title": "Bad",
                "text": "",
                "extra": true
            }]
        }));
        assert!(validate::curriculum(&unknown_key).is_err());

        let bad_duration = base_curriculum(json!({
            "advanced_blocks": [{
                "id": BLK_ID,
                "kind": "video",
                "title": "Bad",
                "text": "",
                "duration_seconds": -5
            }]
        }));
        assert!(validate::curriculum(&bad_duration).is_err());

        // > 12 advanced blocks
        let too_many: Vec<Value> = (0..13)
            .map(|i| {
                json!({
                    "id": format!("33333333-3333-4333-8333-{i:012}"),
                    "kind": "callout",
                    "title": "T",
                    "text": ""
                })
            })
            .collect();
        assert!(
            validate::curriculum(&base_curriculum(json!({ "advanced_blocks": too_many }))).is_err()
        );

        // bad drip fields
        assert!(
            validate::curriculum(&base_curriculum(json!({
                "drip": { "unlock_at": "not-a-date" }
            })))
            .is_err()
        );
        assert!(
            validate::curriculum(&base_curriculum(json!({
                "drip": { "days_after_enrolment": 99999 }
            })))
            .is_err()
        );
        assert!(
            validate::curriculum(&base_curriculum(json!({
                "drip": { "prerequisite_lesson_id": "not-a-uuid" }
            })))
            .is_err()
        );
        assert!(
            validate::curriculum(&base_curriculum(json!({
                "drip": { "unknown": 1 }
            })))
            .is_err()
        );
    }
}
