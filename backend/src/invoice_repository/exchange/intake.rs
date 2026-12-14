//! Confirmed company assignments. All writes, including the price and the
//! retry receipt, are committed together, never as independent HTTP requests.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, Schedule, arguments, parse_uuid_bytes, stamp,
    time, title,
};
use crate::course_price_import::{
    self as rules, ExistingJobStatus, ExistingTarget, ImportDecision,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

mod delivery;
mod eligibility;
mod materials;
mod package;
mod targets;
mod write;
use package::Package;
pub const IMPORT: &str = "/rest/v1/rpc/import_course_json";
pub const IMPORT_BATCH: &str = "/rest/v1/rpc/import_course_json_batch_item";
pub const IMPORT_ROUTES: &[&str] = &[IMPORT, IMPORT_BATCH];

#[derive(Debug)]
pub enum Failure {
    Storage(ReadError),
    Invalid(&'static str),
    Ineligible(&'static str),
    Conflict(&'static str),
    Gone,
}
const BAD: Failure = Failure::Invalid("course_json_internal_price_invalid");
const MATCH: Failure = Failure::Conflict("course_json_existing_match");
const CHANGED: Failure =
    Failure::Conflict("Course exchange request changed or is no longer available");
const DENIED: Failure = Failure::Storage(ReadError::Denied);
type Result<T> = std::result::Result<T, Failure>;
impl From<ReadError> for Failure {
    fn from(e: ReadError) -> Self {
        Self::Storage(e)
    }
}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        match e.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("23P01") => Self::Ineligible("conflict"),
            _ => Self::Storage(e.into()),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    p_request_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_organisation_id: Option<String>,
    p_payload: Value,
    p_publish: bool,
    #[serde(default, deserialize_with = "required_bool")]
    p_create_copy: Option<bool>,
}
fn required_bool<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}
struct Import {
    request: String,
    company: String,
    digest: Vec<u8>,
    copy: Option<bool>,
    data: Package,
    slots: Schedule,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

impl Import {
    fn parse(path: &str, body: &[u8]) -> Result<Self> {
        let args: Args = arguments(body).ok_or(BAD)?;
        if !args.p_publish
            || !IMPORT_ROUTES.contains(&path)
            || (path == IMPORT_BATCH) != args.p_create_copy.is_some()
        {
            return Err(BAD);
        }
        let request = id(&args.p_request_id)?;
        let company = id(args.p_organisation_id.as_deref().ok_or(BAD)?)?;
        let payload = serde_json::to_vec(&args.p_payload).map_err(|_| BAD)?;
        if payload.len() > 196608 || payload.windows(6).any(|s| s == br"\u0000") {
            return Err(BAD);
        }
        // Preserve the deployed receipt bytes so a browser can resume an
        // in-flight batch on either side of the switch. Copy consent adds a
        // fourth field only when explicitly granted.
        let mut receipt = vec![json!(company), Value::Bool(true), args.p_payload.clone()];
        if args.p_create_copy == Some(true) {
            receipt.push(Value::Bool(true));
        }
        let encoded = crate::invoice_repository::canonical::canonical(&Value::Array(receipt));
        let digest = Sha256::digest(encoded.as_bytes()).to_vec();
        let slots = super::schedule(&args.p_payload["run"]["sessions"], true)?;
        let data: Package = serde_json::from_value(args.p_payload).map_err(|_| BAD)?;
        data.validate(&slots)?;
        let result = Self {
            request,
            company,
            digest,
            copy: args.p_create_copy,
            data,
            slots,
        };
        if result.copy == Some(true) && result.data.offer.existing_job_id.is_some() {
            return Err(BAD);
        }
        Ok(result)
    }

    fn decide(&self, existing: Option<ExistingTarget>) -> Result<ImportDecision> {
        use rules::*;
        let offer = &self.data.offer;
        let explicit = offer.existing_job_id.is_some();
        let token = offer.internal_customer_price.to_string();
        decide_import(ImportInput {
            command: match self.copy {
                None => ImportCommand::Single,
                Some(v) => ImportCommand::Batch {
                    create_copy: Property::Value(v),
                },
            },
            price: Property::Value(PriceValue::NumberToken(&token)),
            publish: true,
            linked_course: offer.linked_course,
            audience: Audience::Company,
            publication: offer.publication,
            assignee_is_object: true,
            pricing: Property::Missing,
            training_components: Property::Missing,
            // Called only within the restricted command session.
            permissions: Permissions {
                finance_manage: true,
                finance_gross_read: true,
            },
            matches: match (existing, explicit) {
                (None, _) => CandidateMatches::None,
                (_, true) => CandidateMatches::IncludesSelectedJob,
                _ => CandidateMatches::SingleJob,
            },
            selection: if explicit {
                TargetSelection::Explicit
            } else {
                TargetSelection::Automatic
            },
            existing_target: existing,
            materials_are_empty: self.data.materials.is_empty(),
        })
        .map_err(|e| match e {
            ImportError::MissingPermission => DENIED,
            ImportError::ExistingMatchConflict => MATCH,
            _ => BAD,
        })
    }

    async fn execute(&self, db: &mut PgConnection) -> Result<Value> {
        let allowed: bool = sqlx::query_scalar("select allowed from private.import_writer")
            .fetch_one(&mut *db)
            .await?;
        if !allowed {
            return Err(DENIED);
        }
        if let Some(result) = self.receipt(db).await? {
            return Ok(result);
        }
        let company: String =
            sqlx::query_scalar("select name from private.import_companies where id=$1::text::uuid")
                .bind(&self.company)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        let teacher = self.teacher(db).await?;
        let now = jiff::Timestamp::now().as_microsecond();
        let (target, decision) = if let Some(found) = self.candidate(db, &teacher).await? {
            let facts = self.existing(db, &found, &teacher, now).await?;
            (found, self.decide(Some(facts))?)
        } else {
            let decision = self.decide(None)?;
            let target = self.create(db, &company, &teacher, now).await?;
            (target, decision)
        };
        let cents = match decision {
            ImportDecision::PriceExisting { amount_cents }
            | ImportDecision::AssignAndPriceExisting { amount_cents }
            | ImportDecision::CreateAndPrice { amount_cents, .. } => amount_cents,
            ImportDecision::Unpriced => return Err(BAD),
        };
        crate::invoice_repository::pricing::import_revenue(db, &target.job, cents)
            .await
            .map_err(|e| match e {
                ReadError::Conflict => Failure::Conflict("internal_course_price_conflict"),
                _ => Failure::Storage(e),
            })?;
        sqlx::query("insert into private.import_receipts(actor_id,request_id,request_digest,template_id,course_run_id,job_id,published)
            values(auth.uid(),$1::text::uuid,$2,$3::text::uuid,$4::text::uuid,$5::text::uuid,true)")
            .bind(&self.request).bind(&self.digest).bind(&target.template).bind(&target.run).bind(&target.job).execute(&mut *db).await?;
        let result = target.response();
        let mut detail = result.clone();
        detail["file_count"] = json!(self.data.materials.len());
        write::audit(db, "course.json.imported", &target.job, detail).await?;
        Ok(result)
    }
}
impl InvoiceRepository {
    pub async fn import_company(
        &self,
        session: InvoiceSession,
        path: &str,
        body: &[u8],
    ) -> Result<Vec<u8>> {
        let args: Args = arguments(body).ok_or(ReadError::BadRequest)?;
        if !IMPORT_ROUTES.contains(&path) || (path == IMPORT_BATCH) != args.p_create_copy.is_some()
        {
            return Err(ReadError::BadRequest.into());
        }
        let key = id(&args.p_request_id)?;
        let company = args.p_organisation_id.as_deref().map(id).transpose()?;
        let request = if args.p_payload["offer"]
            .get("internal_customer_price")
            .is_some()
        {
            Some(Import::parse(path, body)?)
        } else {
            None
        };
        let route = if request.is_none() {
            // Select the same restricted command views as a course-package
            // plan. The submitted payload cannot select a different operation.
            "/rpc/platform_json_plan"
        } else if path == IMPORT {
            "/rpc/import_course_json"
        } else {
            "/rpc/import_course_json_batch_item"
        };
        // A concurrent receipt or scheduling change invalidates a serializable
        // snapshot. Re-read everything once, with the original idempotency key.
        for attempt in 0..2 {
            let mut tx = self.transaction(&session, false, route, true).await?;
            let outcome = if let Some(request) = &request {
                request.execute(&mut tx).await
            } else {
                crate::invoice_repository::plan::exchange_item(
                    &mut tx,
                    company.as_deref(),
                    &key,
                    args.p_publish,
                    &args.p_payload,
                    args.p_create_copy,
                )
                .await
            };
            let result = match outcome {
                Ok(data) => tx.commit().await.map(|_| data).map_err(Failure::from),
                Err(e) => {
                    tx.rollback().await?;
                    Err(e)
                }
            };
            match result {
                Err(Failure::Storage(ReadError::Conflict)) if attempt == 0 => continue,
                other => return serde_json::to_vec(&other?).map_err(|_| BAD),
            }
        }
        Err(MATCH)
    }
}
pub(in crate::invoice_repository) async fn plan_price(
    db: &mut PgConnection,
    args: Value,
) -> std::result::Result<Value, ReadError> {
    let bytes = serde_json::to_vec(&args).map_err(|_| ReadError::BadRequest)?;
    let map = |e: Failure| match e {
        Failure::Storage(x) => x,
        Failure::Conflict(_) | Failure::Gone => ReadError::Conflict,
        _ => ReadError::BadRequest,
    };
    Import::parse(IMPORT, &bytes)
        .map_err(map)?
        .execute(db)
        .await
        .map_err(map)
}
