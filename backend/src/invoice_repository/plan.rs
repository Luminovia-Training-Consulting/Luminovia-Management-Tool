//! Multi-action plans reuse the single-item Rust commands in one transaction.
//! A rehearsal always rolls back. Successful writes store structural receipts
//! only, never payloads, secret fields or unfiltered target data.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical, nested::call,
    parse_uuid_bytes,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet};
mod activity_dao;
mod recorded_dao;
pub use activity_dao::{plan_activity_hooks, plan_activity_signatures};
pub use recorded_dao::{RecordedWrite, recorded_hooks};
mod calendar;
mod catalogue;
mod dao;
pub(super) use catalogue::package::exchange_item;
mod course_tools;
mod learning;
mod operations;
mod preferences;
mod settings;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;

const MAX_PLAN_CANONICAL_BYTES: usize = 655_360;

super::api_routes::api_routes! {
 PLAN_ROUTES,PlanRequest,custom;
 Plan(Input),"platform_json_plan",true,execute;
}

#[derive(Clone, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformJsonPlanInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[cfg_attr(feature = "ts-bindings", ts(type = "PlatformJsonPlanDocument"))]
    p_document: Value,
    p_request_id: String,
    p_apply: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformJsonPlanDocument"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    format: String,
    version: u32,
    operations: Vec<Step>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformJsonPlanStep"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Step {
    key: String,
    kind: String,
    action: String,
    #[serde(default, deserialize_with = "some")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    id: Option<String>,
    #[serde(default, deserialize_with = "some")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    revision: Option<String>,
    #[serde(default = "empty")]
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue", optional))]
    values: Value,
}
fn some<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
fn empty() -> Value {
    json!({})
}
struct Operation<'a> {
    action: &'a str,
    kind: &'a str,
    id: Option<&'a str>,
    revision: Option<&'a str>,
    values: Value,
    request: &'a str,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

#[derive(Clone, Copy, PartialEq)]
enum Family {
    Catalogue,
    Learning,
    Calendar,
    CourseTools,
    Operations,
    Preferences,
    Settings,
}
fn family(kind: &str) -> Result<Family> {
    Ok(match kind {
        "job" | "course_template" | "course_run" | "company" | "company_lms" | "lecturer" => {
            Family::Catalogue
        }
        "company_class" | "company_contact" | "learning_program" => Family::Learning,
        "calendar_personal" | "calendar_availability" | "calendar_global" => Family::Calendar,
        "course_teaching_outline"
        | "course_readiness"
        | "course_exam_configuration"
        | "course_quiz_draft"
        | "course_curriculum_draft" => Family::CourseTools,
        "training_venue"
        | "training_delivery"
        | "company_dispatch_settings"
        | "work_template"
        | "training_operational_preset" => Family::Operations,
        "notification_preferences"
        | "contact_visibility"
        | "ui_preferences"
        | "calendar_colors"
        | "dashboard_preferences"
        | "attention_preferences"
        | "profile_topic_preferences"
        | "delivery_preferences"
        | "announcement_publication" => Family::Preferences,
        "assignment_customer_visibility"
        | "chat_retention"
        | "lecturer_compensation_policy"
        | "notification_channels"
        | "job_publication_window"
        | "course_chat_protection"
        | "taxonomy_topic"
        | "announcement_draft" => Family::Settings,
        _ => return Err(BAD),
    })
}
impl Step {
    fn lms(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "company_lms"
                | "company_class"
                | "learning_program"
                | "course_exam_configuration"
                | "course_quiz_draft"
                | "course_curriculum_draft"
        )
    }
    fn validate(&self, deletion: bool) -> Result<()> {
        let group = family(&self.kind)?;
        if self.key.len() > 64
            || !self
                .key
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            || !self
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            || !self.values.is_object()
            || self
                .revision
                .as_deref()
                .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 128)
        {
            return Err(BAD);
        }
        if let Some(key) = &self.id {
            id(key)?;
        }
        match self.action.as_str() {
            "delete" if deletion && self.id.is_some() => return Ok(()),
            "create" if self.id.is_none() && self.revision.is_none() => return Ok(()),
            "read" if self.revision.is_none() => {
                if group == Family::Calendar {
                    return Ok(());
                }
            }
            "update" | "archive" if self.revision.is_some() => {}
            _ => return Err(BAD),
        }
        if self.id.is_none()
            && (self.action == "archive"
                || !matches!(
                    self.kind.as_str(),
                    "assignment_customer_visibility"
                        | "chat_retention"
                        | "lecturer_compensation_policy"
                        | "notification_channels"
                        | "course_chat_protection"
                        | "notification_preferences"
                        | "contact_visibility"
                        | "ui_preferences"
                        | "calendar_colors"
                        | "dashboard_preferences"
                        | "attention_preferences"
                        | "profile_topic_preferences"
                        | "delivery_preferences"
                ))
        {
            return Err(BAD);
        }
        Ok(())
    }
}
fn resolve(value: &mut Value, created: &BTreeMap<String, String>, depth: u8) -> Result<()> {
    if depth > 32 {
        return Err(BAD);
    }
    match value {
        Value::Object(o) if o.contains_key("$ref") => {
            if o.len() != 1 {
                return Err(BAD);
            }
            let key = o["$ref"].as_str().ok_or(BAD)?;
            *value = Value::String(created.get(key).ok_or(BAD)?.clone());
        }
        Value::Object(o) => {
            for v in o.values_mut() {
                resolve(v, created, depth + 1)?
            }
        }
        Value::Array(a) => {
            for v in a.iter_mut() {
                resolve(v, created, depth + 1)?
            }
        }
        _ => {}
    }
    Ok(())
}
async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    match family(op.kind)? {
        Family::Catalogue => Box::pin(catalogue::apply(db, op)).await,
        Family::Learning => Box::pin(learning::apply(db, op)).await,
        Family::CourseTools => Box::pin(course_tools::apply(db, op)).await,
        Family::Operations => Box::pin(operations::apply(db, op)).await,
        Family::Preferences => Box::pin(preferences::apply(db, op)).await,
        Family::Settings => Box::pin(settings::apply(db, op)).await,
        Family::Calendar => Box::pin(calendar::apply(db, op)).await,
    }
}
pub(super) async fn execute_service(db: &mut PgConnection, args: Value) -> Result<Value> {
    execute(db, serde_json::from_value(args).map_err(|_| BAD)?).await
}
impl InvoiceRepository {
    async fn regular_plan(&self, session: InvoiceSession, req: PlanRequest) -> Result<Vec<u8>> {
        let Endpoint::Plan(input) = req.0;
        for attempt in 0..super::SERIALIZABLE_RETRY_ATTEMPTS {
            let req = PlanRequest(Endpoint::Plan(input.clone()));
            let (path, write, fresh) = req.route_meta();
            let mut tx = self
                .request_transaction(&session, false, path, write, fresh)
                .await?;
            let outcome = match req.invoke(&mut tx).await {
                Ok(data) => tx.commit().await.map(|_| data).map_err(ReadError::from),
                Err(error) => {
                    tx.rollback().await?;
                    Err(error)
                }
            };
            match outcome {
                Err(error) if super::should_retry_conflict(error, attempt) => continue,
                other => return serde_json::to_vec(&other?).map_err(|_| INVALID),
            }
        }
        Err(STALE)
    }

    pub async fn plan(&self, session: InvoiceSession, request: PlanRequest) -> Result<Vec<u8>> {
        let Endpoint::Plan(input) = &request.0;
        // A deletion must be the sole operation. Never execute ordinary
        // user commands on a connection with cross-tenant review authority.
        if !input.p_document["operations"]
            .as_array()
            .is_some_and(|ops| ops.iter().any(|op| op["action"] == "delete"))
        {
            return self.regular_plan(session, request).await;
        }
        let Endpoint::Plan(input) = request.0;
        let request = id(&input.p_request_id)?;
        let wire = canonical(&input.p_document);
        if wire.len() > MAX_PLAN_CANONICAL_BYTES {
            return Err(BAD);
        }
        let doc: Document = serde_json::from_value(input.p_document).map_err(|_| BAD)?;
        let [step] = doc.operations.as_slice() else {
            return Err(BAD);
        };
        if doc.format != "luminovia.platform.plan" || doc.version != 1 || step.action != "delete" {
            return Err(BAD);
        }
        step.validate(true)?;
        let target = id(step.id.as_deref().ok_or(BAD)?)?;
        let command = super::deletion_review::platform::Command {
            request: &request,
            key: &step.key,
            kind: &step.kind,
            target: &target,
            revision: step.revision.as_deref(),
            values: &step.values,
            apply: input.p_apply,
            digest: Sha256::digest(wire).to_vec(),
        };
        super::deletion_review::platform::execute(self, &session, command).await
    }
}
async fn execute(db: &mut PgConnection, p: Input) -> Result<Value> {
    if !p.p_apply {
        use sqlx::Connection;
        let mut preview = db.begin().await?;
        let outcome = super::publication::collect(execute_steps(&mut preview, p)).await;
        preview.rollback().await?;
        return outcome.map(|(result, _)| result);
    }
    let (result, pending) = super::publication::collect(execute_steps(db, p)).await?;
    super::publication::flush(db, pending).await?;
    Ok(result)
}
async fn execute_steps(db: &mut PgConnection, p: Input) -> Result<Value> {
    let request = id(&p.p_request_id)?;
    let wire = canonical(&p.p_document);
    if wire.len() > MAX_PLAN_CANONICAL_BYTES {
        return Err(BAD);
    }
    let doc: Document = serde_json::from_value(p.p_document).map_err(|_| BAD)?;
    if doc.format != "luminovia.platform.plan"
        || doc.version != 1
        || !(1..=25).contains(&doc.operations.len())
    {
        return Err(BAD);
    }
    let mut unique = BTreeSet::new();
    for step in &doc.operations {
        step.validate(false)?;
        if !unique.insert(step.key.as_str()) {
            return Err(BAD);
        }
    }
    drop(unique);
    let writes = doc.operations.iter().any(|op| op.action != "read");
    let actor: String = crate::invoice_repository::projection_dao::plan_batch_account()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if crate::invoice_repository::row_dao::plan_batch_roles()
        .all(&mut *db)
        .await?
        .is_empty()
    {
        return Err(DENIED);
    }
    if doc.operations.iter().any(Step::lms)
        && crate::invoice_repository::projection_dao::plan_batch_platform()
            .scalar_optional::<bool>(&mut *db)
            .await?
            != Some(true)
    {
        return Err(DENIED);
    }
    let hash = Sha256::digest(wire).to_vec();
    let mut prior = None;
    if p.p_apply {
        crate::invoice_repository::context_dao::Lock::key(format!(
            "platform-json-plan:{actor}:{request}"
        ))
        .acquire(&mut *db)
        .await?;
        if let Some((saved, receipts)) =
            crate::invoice_repository::projection_dao::plan_batch_receipts_for_request_id(&request)
                .record_optional::<(Vec<u8>, String)>(&mut *db)
                .await?
        {
            if saved != hash {
                return Err(BAD);
            }
            let records: Vec<Value> = serde_json::from_str(&receipts).map_err(|_| INVALID)?;
            if records.len() != doc.operations.len() {
                return Err(INVALID);
            }
            prior = Some(records);
        }
    }
    let mut created = BTreeMap::new();
    let mut revisions = BTreeMap::<String, Value>::new();
    let mut results = vec![];
    let mut receipts = vec![];
    for (n, step) in doc.operations.into_iter().enumerate() {
        let Step {
            key,
            kind,
            action,
            id: raw,
            revision,
            mut values,
        } = step;
        let target = raw.as_deref().map(id).transpose()?;
        if action == "create"
            && kind == "job"
            && let Some(reference) = values["run_id"]["$ref"].as_str()
        {
            if values.get("run_revision").is_some() {
                return Err(BAD);
            }
            let rev = revisions.get(reference).ok_or(BAD)?.clone();
            values["run_revision"] = rev;
        }
        resolve(&mut values, &created, 0)?;
        if action == "update"
            && kind == "job"
            && values.get("platform_share_per_teaching_day").is_some()
        {
            let row = dao::price_authority(db, target.as_deref().ok_or(BAD)?)
                .await?
                .ok_or(DENIED)?;
            if row.try_get::<bool, _>("company_internal")?
                || !row.try_get::<bool, _>("gross")?
                    && (!row.try_get::<bool, _>("courses")?
                        || !row.try_get::<bool, _>("pricing")?
                        || !row.try_get::<bool, _>("priced")?
                        || [
                            "gross_amount",
                            "gross_total_amount",
                            "currency",
                            "rate_unit",
                        ]
                        .iter()
                        .any(|&field| values.get(field).is_some()))
            {
                return Err(DENIED);
            }
        }
        let digest = format!(
            "{:x}",
            Sha256::digest(format!(
                "platform-json-plan-operation:{actor}:{request}:{key}"
            ))
        );
        let op_request = format!(
            "{}-{}-{}-{}-{}",
            &digest[..8],
            &digest[8..12],
            &digest[12..16],
            &digest[16..20],
            &digest[20..32]
        );
        let mut raw = if let Some(batch) = &prior
            && action != "read"
        {
            batch[n].clone()
        } else {
            apply(
                db,
                Operation {
                    action: &action,
                    kind: &kind,
                    id: target.as_deref(),
                    revision: revision.as_deref(),
                    values,
                    request: &op_request,
                },
            )
            .await?
        };
        if !raw.is_object() {
            return Err(INVALID);
        }
        let mut result = json!({});
        for field in ["id", "revision"] {
            if !raw[field].is_null() {
                result[field] = raw[field].take();
            }
        }
        if action == "create" {
            created.insert(key.clone(), id(result["id"].as_str().ok_or(INVALID)?)?);
            if kind == "course_run" {
                revisions.insert(key.clone(), result["revision"].clone());
            }
        }
        receipts.push(if p.p_apply && action != "read" {
            result.clone()
        } else {
            Value::Null
        });
        if (!p.p_apply || action == "read") && raw.get("values").is_some() {
            result["values"] = raw["values"].take();
        }
        if action == "read" && raw.get("editable").is_some() {
            result["editable"] = raw["editable"].take();
        }
        result["key"] = json!(key);
        result["kind"] = json!(kind);
        result["action"] = json!(action);
        results.push(result);
    }
    if p.p_apply && writes && prior.is_none() {
        super::orders::recorded::flush(db).await?;
        crate::invoice_repository::insert_dao::plan_batch_receipts(
            db,
            request,
            hash,
            serde_json::to_string(&receipts).map_err(|_| INVALID)?,
        )
        .await?;
    }
    Ok(
        json!({"format":"luminovia.platform.result","version":1,"applied":p.p_apply,"results":results}),
    )
}

#[cfg(test)]
#[test]
fn plan_canonical_cap_covers_640kib_within_768kib_body_limit() {
    assert_eq!(MAX_PLAN_CANONICAL_BYTES, 655_360);
    const {
        assert!(MAX_PLAN_CANONICAL_BYTES > 524_288);
        assert!(MAX_PLAN_CANONICAL_BYTES < 768 * 1024);
    }
}
