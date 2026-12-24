//! Portable customer drafts and standalone marketplace requests. Reuse the
//! editor and order workflow inside one transaction, including receipt replay.
use super::canonical::CourseDigest;
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical, catalogue,
    editor, exchange, parse_uuid_bytes, period::utc,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;
pub(super) mod offer;
pub use dao::import_offer_statement;
pub(super) mod package;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
IMPORT_ORDERS_ROUTES,ImportOrdersRequest,custom;
Single(Input),"company_import_course_json",true,single;
Batch(BatchItem),"company_import_course_json_batch_item",true,batch;
}
#[derive(Clone, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyImportCourseJsonInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    p_request_id: String,
    p_organisation_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "CourseJsonPackage"))]
    p_payload: Value,
}
#[derive(Clone, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyImportCourseJsonBatchItemInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct BatchItem {
    p_request_id: String,
    p_organisation_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "CourseJsonPackage"))]
    p_payload: Value,
    p_create_copy: bool,
}
impl ImportOrdersRequest {
    fn clone_request(&self) -> Self {
        match &self.0 {
            Endpoint::Single(input) => Self(Endpoint::Single(input.clone())),
            Endpoint::Batch(item) => Self(Endpoint::Batch(item.clone())),
        }
    }
}
impl InvoiceRepository {
    // Re-read the committed receipt if a concurrent duplicate hits a
    // serialization or unique-key collision during invoke or commit.
    pub async fn import_orders(
        &self,
        session: InvoiceSession,
        req: ImportOrdersRequest,
    ) -> Result<Vec<u8>> {
        let (path, write, fresh) = req.route_meta();
        for attempt in 0..super::SERIALIZABLE_RETRY_ATTEMPTS {
            let mut tx = self
                .request_transaction(&session, false, path, write, fresh)
                .await?;
            let current = req.clone_request();
            let outcome = match current.invoke(&mut tx).await {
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
}
async fn single(db: &mut PgConnection, p: Input) -> Result<Value> {
    p.execute(db, None).await
}
async fn batch(db: &mut PgConnection, p: BatchItem) -> Result<Value> {
    Input {
        p_request_id: p.p_request_id,
        p_organisation_id: p.p_organisation_id,
        p_payload: p.p_payload,
    }
    .execute(db, Some(p.p_create_copy))
    .await
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
struct Saved {
    template: Option<String>,
    run: Option<String>,
    request: Option<String>,
}
impl Saved {
    fn output(&self) -> Value {
        json!({"template_id":self.template,"course_run_id":self.run,"client_request_id":self.request,"job_id":null,"published":false})
    }
    async fn replay(db: &mut PgConnection, digest: &CourseDigest) -> Result<Option<Self>> {
        let Some(row) = crate::invoice_repository::projection_dao::order_import_replay()
            .row_optional(db)
            .await?
        else {
            return Ok(None);
        };
        if !digest.matches(row.try_get::<&[u8], _>("request_digest")?)
            || row.try_get::<Option<bool>, _>("same_company")? != Some(true)
            || !row.try_get::<bool, _>("available")?
        {
            return Err(STALE);
        }
        Ok(Some(Self {
            template: row.try_get("template_id")?,
            run: row.try_get("course_run_id")?,
            request: row.try_get("client_request_id")?,
        }))
    }
    async fn persist(
        &self,
        db: &mut PgConnection,
        company: &str,
        key: &str,
        digest: &[u8],
    ) -> Result<()> {
        crate::invoice_repository::insert_dao::order_import_receipt(
            &mut *db,
            key,
            digest,
            company,
            self.template.as_deref(),
            self.run.as_deref(),
            self.request.as_deref(),
        )
        .await?;
        let target = self
            .request
            .as_ref()
            .or(self.run.as_ref())
            .or(self.template.as_ref())
            .ok_or(INVALID)?;
        crate::invoice_repository::journal_dao::order_import_audit(
            db,
            target,
            &(json!({"organisation_id":company,"client_request_id":self.request}).to_string()),
        )
        .await?;
        Ok(())
    }
}
impl Input {
    async fn execute(self, db: &mut PgConnection, copy: Option<bool>) -> Result<Value> {
        let company = id(&self.p_organisation_id)?;
        let key = id(&self.p_request_id)?;
        let mut payload = self.p_payload;
        local_context!(&mut *db,
            "order_import_org" => &company,
            "order_import_key" => &key,
        )
        .await?;
        crate::invoice_repository::row_dao::order_import_scope()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let digest = CourseDigest::company(&company, &payload)?;
        package::envelope(&payload)?;
        let candidate = if let Some(copy) = copy {
            Some((package::batch_lock(db, &company, &payload).await?, copy))
        } else {
            None
        };
        crate::invoice_repository::context_dao::Lock::actor("client-request:", "")
            .acquire(&mut *db)
            .await?;
        dao::lock_scope(db).await?;
        crate::invoice_repository::context_dao::Lock::actor("course-json:", format!(":{}", key))
            .acquire(&mut *db)
            .await?;
        if let Some(prior) = Saved::replay(db, &digest).await? {
            return Ok(prior.output());
        }
        // Company packages cannot specify an assignee. An explicit copy may
        // therefore bypass a title/schedule match but never a changed receipt.
        if let Some((item, false)) = candidate
            && exchange::company_match(db, &company, item).await?
        {
            return Err(ReadError::ExistingCourse);
        }
        package::validate(&mut payload)?;
        let topics = package::topics(
            db,
            payload["course"].get("topics"),
            package::TopicScope::Company,
        )
        .await?;
        let saved = if payload["offer"].is_null() {
            let mut course = payload["course"].take();
            course.as_object_mut().ok_or(BAD)?.remove("topics");
            course["topic_ids"] = json!(topics);
            course["owner_organisation_id"] = json!(company);
            let template = editor::create_record(db, true, course).await?;
            let mut run = payload["run"].take();
            let run = if run.is_null() {
                None
            } else {
                run["template_id"] = json!(template);
                run["organisation_id"] = json!(company);
                run["published"] = json!(false);
                run["archived"] = json!(false);
                Some(editor::create_record(db, false, run).await?)
            };
            Saved {
                template: Some(template),
                run,
                request: None,
            }
        } else {
            let request = offer::submit(db, &company, &key, &payload, topics).await?;
            Saved {
                template: None,
                run: None,
                request: Some(request),
            }
        };
        saved.persist(db, &company, &key, digest.bytes()).await?;
        Ok(saved.output())
    }
}
