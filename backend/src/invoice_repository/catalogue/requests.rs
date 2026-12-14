//! Company course requests. Serialize updates against publication using the
//! original request row; the version check is made only after taking the lock.
use super::{
    super::{orders, period::stamp},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_request_id: String,
    p_before: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_request_id: String,
    p_expected_version: i32,
    p_brief: Brief,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    teaching_units: u16,
    unit_minutes: u8,
    #[serde(default)]
    instructions: String,
    #[serde(default)]
    required_documents: Vec<String>,
    #[serde(default)]
    documents: Vec<Document>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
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
        sqlx::query("select set_config('luminovia.request_id',$1,true)")
            .bind(&key)
            .execute(&mut *db)
            .await?;
        if lock {
            sqlx::query(
                "select id from private.request_write_requests where id=$1::text::uuid for update",
            )
            .bind(&key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        }
        let r=sqlx::query("select status::text,job_id::text,payload::text,portable_offer::text,version,content::text from private.request_selection").fetch_optional(db).await?.ok_or(DENIED)?;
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
        sqlx::query("insert into private.request_write_history(request_id,actor_id,event,snapshot) values($1::text::uuid,auth.uid(),$2,$3::text::jsonb)").bind(&self.key).bind(event).bind(snapshot.to_string()).execute(&mut *db).await?;
        sqlx::query("select set_config('luminovia.order_receipts','',true)")
            .execute(db)
            .await?;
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
            let hashes:Vec<Option<String>>=sqlx::query_scalar("select sha256 from private.request_materials where id=any($1::text[]::uuid[]) and scope='personal'").bind(&keys).fetch_all(db).await?;
            if hashes.len() != keys.len()
                || hashes.iter().any(|h| {
                    h.as_deref().is_none_or(|s| {
                        s.len() != 64
                            || !s
                                .bytes()
                                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
                    })
                })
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
            sqlx::query("insert into private.request_write_briefs(request_id,content,version) values($1::text::uuid,$2::text::jsonb,1)").bind(&self.key).bind(&content).execute(&mut *db).await?
        } else {
            sqlx::query("update private.request_write_briefs set content=$2::text::jsonb,version=$3,updated_at=clock_timestamp() where request_id=$1::text::uuid and version=$4").bind(&self.key).bind(&content).bind(self.version.checked_add(1).ok_or(INVALID)?).bind(self.version).execute(&mut *db).await?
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
    if sqlx::query("update private.request_write_requests set status='cancelled' where id=$1::text::uuid and status='submitted' and job_id is null").bind(&request.key).execute(&mut *db).await?.rows_affected()!=1{return Err(STALE);}
    request.status = "cancelled".to_owned();
    request.revision(db, "cancelled").await?;
    sqlx::query("insert into private.request_write_audit(actor_id,action,resource_id) values(auth.uid(),'client.request_cancelled',$1::text::uuid)").bind(&request.key).execute(db).await?;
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
        for r in sqlx::query("select id::text,original_name,sha256 from private.request_materials where id=any($1::text[]::uuid[]) order by original_name,id limit 20").bind(ids).fetch_all(db).await?{
    let key:&str=r.try_get(0)?;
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
    for r in sqlx::query("select id,event,snapshot::text,created_at::text from private.request_history where ($1::bigint is null or id<$1) order by id desc limit 25").bind(args.p_before).fetch_all(db).await?{
  data.push(json!({"id":r.try_get::<i64,_>(0)?,"event":r.try_get::<&str,_>(1)?,"snapshot":parse(r.try_get(2)?)?,"created_at":utc(stamp(r.try_get(3)?)?)}));
 }
    Ok(Value::Array(data))
}
