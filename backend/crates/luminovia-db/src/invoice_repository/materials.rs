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
