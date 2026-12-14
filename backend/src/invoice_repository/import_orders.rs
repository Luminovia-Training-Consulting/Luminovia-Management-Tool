//! Portable customer drafts and standalone marketplace requests. Reuse the
//! editor and order workflow inside one transaction, including receipt replay.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical, catalogue,
    editor, exchange, parse_uuid_bytes, period::utc,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
pub(super) mod offer;
pub(super) mod package;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
IMPORT_ORDERS_ROUTES,ImportOrdersRequest,import_orders;
Single(Input),"company_import_course_json",true,single;
Batch(BatchItem),"company_import_course_json_batch_item",true,batch;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    p_request_id: String,
    p_organisation_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchItem {
    p_request_id: String,
    p_organisation_id: String,
    p_payload: Value,
    p_create_copy: bool,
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
    async fn replay(db: &mut PgConnection, digest: &[u8]) -> Result<Option<Self>> {
        let Some(row)=sqlx::query("select request_digest,same_company,available,template_id::text,course_run_id::text,client_request_id::text from private.order_import_replay").fetch_optional(db).await? else{return Ok(None)};
        if row.try_get::<Vec<u8>, _>("request_digest")? != digest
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
        sqlx::query("insert into private.order_import_receipt(actor_id,request_id,request_digest,company_organisation_id,template_id,course_run_id,client_request_id,published)
 values(auth.uid(),$1::text::uuid,$2,$3::text::uuid,$4::text::uuid,$5::text::uuid,$6::text::uuid,false)").bind(key).bind(digest).bind(company).bind(&self.template).bind(&self.run).bind(&self.request).execute(&mut *db).await?;
        let target = self
            .request
            .as_ref()
            .or(self.run.as_ref())
            .or(self.template.as_ref())
            .ok_or(INVALID)?;
        sqlx::query("insert into private.order_import_audit(actor_id,action,resource_id,details) values(auth.uid(),'course.json.company_imported',$1::text::uuid,$2::text::jsonb)").bind(target).bind(json!({"organisation_id":company,"client_request_id":self.request}).to_string()).execute(db).await?;
        Ok(())
    }
}
impl Input {
    async fn execute(self, db: &mut PgConnection, copy: Option<bool>) -> Result<Value> {
        let company = id(&self.p_organisation_id)?;
        let key = id(&self.p_request_id)?;
        let mut payload = self.p_payload;
        sqlx::query("select set_config('luminovia.order_import_org',$1,true),set_config('luminovia.order_import_key',$2,true)").bind(&company).bind(&key).execute(&mut *db).await?;
        sqlx::query("select actor from private.order_import_scope")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let raw = canonical(&payload);
        if raw.len() > 196608 || package::has_nul(&payload) {
            return Err(BAD);
        }
        package::envelope(&payload)?;
        let candidate = if let Some(copy) = copy {
            Some((package::batch_lock(db, &company, &payload).await?, copy))
        } else {
            None
        };
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('client-request:'||auth.uid()::text,0))",
        )
        .execute(&mut *db)
        .await?;
        for query in [
            "select id from private.order_import_account for share",
            "select user_id from private.order_import_role for share",
            "select organisation_id from private.order_import_membership for share",
            "select id from private.order_import_company for share",
        ] {
            sqlx::query(query)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-json:'||auth.uid()::text||':'||$1::text,0))").bind(&key).execute(&mut *db).await?;
        let digest = Sha256::digest(
            canonical(&json!(["company-course-json-v1", company, payload])).as_bytes(),
        )
        .to_vec();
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
        let topics = package::topics(db, payload["course"].get("topics")).await?;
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
        saved.persist(db, &company, &key, &digest).await?;
        Ok(saved.output())
    }
}
