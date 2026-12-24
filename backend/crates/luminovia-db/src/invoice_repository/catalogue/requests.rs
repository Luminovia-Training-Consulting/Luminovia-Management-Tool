//! Company course requests. Serialize updates against publication using the
//! original request row; the version check is made only after taking the lock.
use super::{
    super::{orders, period::stamp},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) mod entry;
pub use entry::submission_hooks;
mod wire_read_dao;
pub use wire_read_dao::{cancellation_hooks, cancellation_signature};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClientRequestKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClientRequestHistoryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_request_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before: Option<i64>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveClientRequestBriefInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Edit {
    p_request_id: String,
    p_expected_version: i32,
    p_brief: Brief,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClientRequestBriefPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Brief {
    teaching_units: u16,
    unit_minutes: u8,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    instructions: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Vec<String>>", optional))]
    required_documents: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Vec<Document>>", optional))]
    documents: Vec<Document>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ClientRequestBriefDocumentPayload")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    version_id: String,
    category: String,
}
struct Request {
    key: String,
    status: String,
    job: Option<String>,
    payload: Value,
    offer: Option<Value>,
    version: i32,
    brief: Value,
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
impl Request {
    async fn select(db: &mut PgConnection, key: &str, lock: bool) -> Result<Self> {
        let key = id(key)?;
        local_context!(&mut *db, "request_id" => &key).await?;
        if lock {
            crate::invoice_repository::row_dao::request_write_requests(&key)
                .optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        let r = crate::invoice_repository::projection_dao::request_selection()
            .row_optional(db)
            .await?
            .ok_or(DENIED)?;
        Ok(Self {
            key,
            status: r.try_get(0)?,
            job: r.try_get(1)?,
            payload: parse(r.try_get(2)?)?,
            offer: r.try_get::<Option<&str>, _>(3)?.map(parse).transpose()?,
            version: r.try_get::<Option<i32>, _>(4)?.unwrap_or(0),
            brief: r
                .try_get::<Option<&str>, _>(5)?
                .map(parse)
                .transpose()?
                .unwrap_or(Value::Null),
        })
    }
    fn editable(&self) -> bool {
        self.status == "submitted" && self.job.is_none()
    }
    async fn revision(&self, db: &mut PgConnection, event: &str) -> Result<()> {
        let snapshot = json!({"payload":self.payload,"status":self.status,"job_id":self.job,"brief":self.brief,"brief_version":self.version});
        crate::invoice_repository::insert_dao::request_write_history(
            &mut *db,
            &self.key,
            event,
            snapshot.to_string(),
        )
        .await?;
        local_context!(db, "order_receipts" => "").await?;
        Ok(())
    }
    async fn normalize(&self, db: &mut PgConnection, b: Brief) -> Result<Value> {
        if !(1..=9999).contains(&b.teaching_units)
            || !matches!(b.unit_minutes, 45 | 60)
            || b.instructions.chars().count() > 4000
            || b.instructions.contains('\0')
            || b.required_documents.len() > 30
            || b.documents.len() > 20
        {
            return Err(BAD);
        }
        let mut planned = 0_i128;
        for slot in self.payload["sessions"].as_array().ok_or(INVALID)? {
            let instant = |key: &str| {
                slot[key]
                    .as_str()
                    .ok_or(INVALID)?
                    .parse::<Timestamp>()
                    .map_err(|_| INVALID)
            };
            let elapsed =
                instant("ends_at")?.as_nanosecond() - instant("starts_at")?.as_nanosecond();
            if elapsed <= 0 {
                return Err(INVALID);
            }
            planned += elapsed;
        }
        if i128::from(b.teaching_units) * i128::from(b.unit_minutes) * 60_000_000_000 > planned {
            return Err(BAD);
        }
        let mut required = vec![];
        for label in &b.required_documents {
            let s = label.trim();
            if s.is_empty() || s.chars().count() > 300 || s.contains('\0') {
                return Err(BAD);
            }
            required.push(s);
        }
        let mut docs = vec![];
        let mut ids = BTreeSet::new();
        for doc in b.documents {
            let key = id(&doc.version_id)?;
            if !matches!(doc.category.as_str(), "material" | "report") || !ids.insert(key.clone()) {
                return Err(BAD);
            }
            docs.push(json!({"version_id":key,"category":doc.category}));
        }
        if !ids.is_empty() {
            let keys: Vec<_> = ids.into_iter().collect();
            let hashes = wire_read_dao::material_hashes(db, &keys).await?;
            if hashes.len() != keys.len()
                || hashes.iter().any(|h| !h.as_deref().is_some_and(valid_hash))
            {
                return Err(DENIED);
            }
        }
        Ok(
            json!({"teaching_units":b.teaching_units,"unit_minutes":b.unit_minutes,"instructions":b.instructions,"required_documents":required,"documents":docs}),
        )
    }
    async fn store(&mut self, db: &mut PgConnection, brief: Value) -> Result<()> {
        if !self.editable() {
            return Err(STALE);
        }
        orders::begin(db).await?;
        let content = brief.to_string();
        let change = if self.version == 0 {
            crate::invoice_repository::insert_dao::request_write_briefs(
                &mut *db, &self.key, &content,
            )
            .await?
        } else {
            let action_at = jiff::Timestamp::now().to_string();
            crate::invoice_repository::mutation_dao::update_request_write_briefs(
                &mut *db,
                &self.key,
                &content,
                self.version.checked_add(1).ok_or(INVALID)?,
                self.version,
                &action_at,
            )
            .await?
        };
        if change.rows_affected() != 1 {
            return Err(STALE);
        }
        self.version += 1;
        self.brief = brief;
        self.revision(db, "brief_saved").await
    }
}
pub(super) async fn save(db: &mut PgConnection, args: Edit) -> Result<Value> {
    let mut request = Request::select(db, &args.p_request_id, true).await?;
    if request.version != args.p_expected_version || !request.editable() {
        return Err(STALE);
    }
    let normalized = request.normalize(db, args.p_brief).await?;
    request.store(db, normalized).await?;
    Ok(json!(request.version))
}
pub(super) async fn cancel(db: &mut PgConnection, args: Key) -> Result<Value> {
    let mut request = Request::select(db, &args.p_request_id, true).await?;
    if request.job.is_none() && request.status == "cancelled" {
        return Ok(Value::Null);
    }
    if !request.editable() {
        return Err(BAD);
    }
    orders::begin(db).await?;
    if wire_read_dao::cancel(db, &request.key).await? != 1 {
        return Err(STALE);
    }
    request.status = "cancelled".to_owned();
    request.revision(db, "cancelled").await?;
    crate::invoice_repository::journal_dao::request_write_audit_client_request_cancelled(
        db,
        &request.key,
    )
    .await?;
    Ok(Value::Null)
}
pub(super) async fn read(db: &mut PgConnection, args: Key) -> Result<Value> {
    let request = Request::select(db, &args.p_request_id, false).await?;
    let mut categories = BTreeMap::new();
    for doc in request.brief["documents"].as_array().into_iter().flatten() {
        categories.insert(doc["version_id"].as_str().ok_or(INVALID)?, &doc["category"]);
    }
    let mut docs = vec![];
    if !categories.is_empty() {
        let ids: Vec<_> = categories.keys().copied().collect();
        for r in crate::invoice_repository::projection_dao::request_materials_for_many_id(&ids)
            .row_all(db)
            .await?
        {
            let key: &str = r.try_get(0)?;
            docs.push(json!({"version_id":key,"category":categories.get(key).ok_or(INVALID)?,"name":r.try_get::<&str,_>(1)?,"sha256":r.try_get::<Option<&str>,_>(2)?}));
        }
    }
    let mut result = json!({"version":request.version,"brief":request.brief,"editable":request.editable(),"documents":docs});
    if let Some(offer) = request.offer {
        result["portable_offer"] = offer;
    }
    Ok(result)
}
pub(super) async fn history(db: &mut PgConnection, args: Page) -> Result<Value> {
    Request::select(db, &args.p_request_id, false).await?;
    let mut data = vec![];
    for r in wire_read_dao::history(db, args.p_before).await? {
        data.push(json!({"id":r.try_get::<i64,_>(0)?,"event":r.try_get::<&str,_>(1)?,"snapshot":parse(r.try_get(2)?)?,"created_at":utc(stamp(r.try_get(3)?)?)}));
    }
    Ok(Value::Array(data))
}
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PublishClientRequestInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Publish {
    p_request_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue", optional))]
    p_platform_percent: Value,
    #[serde(default = "terms")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_terms: String,
    #[serde(default = "contract")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_requires_contract: bool,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_claim_deadline: Option<String>,
}
fn terms() -> String {
    "Accepted lecturer assignment terms.".into()
}
fn contract() -> bool {
    true
}
fn percent(v: &Value) -> Result<Option<i64>> {
    if v.is_null() {
        return Ok(None);
    }
    let n = luminovia_domain::dashboard::cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(0..=10000).contains(&n) {
        return Err(BAD);
    }
    Ok(Some(n))
}
pub(super) async fn publish(db: &mut PgConnection, mut p: Publish) -> Result<Value> {
    use crate::invoice_repository::{jobs::creation::publish_request, training::receipts::epoch};
    let mut request = Request::select(db, &p.p_request_id, true).await?;
    let r = operations_dao::publication(db).await?.ok_or(DENIED)?;
    let gross: bool = r.try_get(4)?;
    let creation = r.try_get::<Option<&str>, _>(1)?.map(parse).transpose()?;
    if !gross {
        let options = creation.as_ref().ok_or(DENIED)?;
        if p.p_platform_percent.is_null()
            || percent(&options["platform_percent"])? != percent(&p.p_platform_percent)?
            || !options["payload"]["platform_share_per_teaching_day"].is_null()
            || !options["payload"]["platform_share_fixed_total"].is_null()
        {
            return Err(DENIED);
        }
    }
    if request.status == "cancelled"
        || p.p_terms.trim().is_empty()
        || p.p_terms.chars().count() > 12000
        || p.p_terms.contains('\0')
    {
        return Err(BAD);
    }
    let internal = request.payload["own_lecturers_only"] == true
        && request.payload["gross_total_amount"].as_f64() == Some(0.0);
    if internal {
        p.p_requires_contract = false;
        p.p_platform_percent = Value::Null;
    }
    let rate = percent(&p.p_platform_percent)?;
    let deadline = p
        .p_claim_deadline
        .as_deref()
        .map(|s| s.parse::<Timestamp>().map_err(|_| BAD))
        .transpose()?;
    if deadline.is_some_and(|ts| ts.as_nanosecond() % 1000 != 0) {
        return Err(BAD);
    }
    let epoch = deadline.map(epoch).unwrap_or_else(|| "null".to_owned());
    let mut options = json!({"terms":p.p_terms,"requires_contract":p.p_requires_contract,"platform_percent":p.p_platform_percent});
    let mut encoded = options.to_string();
    encoded.pop();
    encoded.push_str(&format!(r#","claim_deadline_epoch":{epoch}}}"#));
    if let Some(key) = request.job {
        if let Some(raw) = r.try_get::<Option<&str>, _>(2)? {
            let old = parse(raw)?;
            if old["terms"] != p.p_terms
                || old["requires_contract"] != p.p_requires_contract
                || percent(&old["platform_percent"])? != rate
                || old["claim_deadline_epoch"].as_f64() != parse(&epoch)?.as_f64()
                || old.as_object().is_none_or(|o| o.len() != 4)
            {
                return Err(STALE);
            }
        } else {
            let previous = wire_read_dao::previous(db).await?.ok_or(STALE)?;
            let prior = r
                .try_get::<Option<&str>, _>(3)?
                .map(parse)
                .transpose()?
                .unwrap_or(Value::Null);
            if previous.try_get::<&str, _>(0)? != p.p_terms
                || previous.try_get::<bool, _>(1)? != p.p_requires_contract
                || previous
                    .try_get::<Option<&str>, _>(2)?
                    .map(stamp)
                    .transpose()?
                    != deadline
                || percent(&prior)? != rate
                || !internal && previous.try_get::<Option<&str>, _>(3)? != Some("role_split")
            {
                return Err(STALE);
            }
        }
        return Ok(json!(key));
    }
    if !request.editable() || creation.is_none() && !request.content(db).await? {
        return Err(BAD);
    }
    options["claim_deadline"] = json!(deadline.map(utc));
    let job = publish_request(
        db,
        r.try_get(0)?,
        request.payload.clone(),
        options,
        internal,
    )
    .await?;
    orders::begin(db).await?;
    if !catalogue_activity_dao::publish(
        db,
        &job,
        p.p_platform_percent.as_number().map(ToString::to_string),
        encoded,
        &request.key,
    )
    .await?
    {
        return Err(STALE);
    }
    request.job = Some(job.clone());
    request.status = "published".into();
    request.revision(db, "published").await?;
    crate::invoice_repository::journal_dao::request_write_audit_client_request_published(
        db,
        &request.key,
    )
    .await?;
    Ok(json!(job))
}
