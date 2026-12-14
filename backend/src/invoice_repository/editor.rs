//! Course authoring from the editor, with one permission snapshot per save.
//! Linked offers share the Rust job amendment workflow.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments,
    canonical::canonical,
    framework, parse_uuid_bytes,
    period::{bounded, stamp, utc},
    records::instant,
};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

mod linked;
mod run;
mod template;
const TEMPLATE: &str = "/rest/v1/rpc/save_course_template";
const RUN: &str = "/rest/v1/rpc/save_course_run";
const ACCESS: &str = "/rest/v1/rpc/company_course_draft_access";
const SNAPSHOT: &str = "/rest/v1/rpc/company_course_draft_snapshot";
pub const EDITOR_ROUTES: &[&str] = &[TEMPLATE, RUN, ACCESS, SNAPSHOT];
#[derive(Debug)]
pub enum EditError {
    Storage(ReadError),
    Locked,
    Framework,
}
impl From<ReadError> for EditError {
    fn from(e: ReadError) -> Self {
        Self::Storage(e)
    }
}
impl From<sqlx::Error> for EditError {
    fn from(e: sqlx::Error) -> Self {
        Self::Storage(e.into())
    }
}
type Result<T> = std::result::Result<T, EditError>;
const BAD: EditError = EditError::Storage(ReadError::BadRequest);
const DENIED: EditError = EditError::Storage(ReadError::Denied);
const STALE: EditError = EditError::Storage(ReadError::Conflict);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    p_organisation_id: String,
    p_run_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    #[serde(deserialize_with = "nullable_id")]
    p_id: Option<String>,
    p_payload: Value,
}
fn nullable_id<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
fn id(raw: &str) -> Result<String> {
    parse_uuid_bytes(raw).map_err(|_| BAD)?;
    Ok(raw.to_ascii_lowercase())
}
fn optional(raw: &Value) -> Result<Option<String>> {
    if raw.is_null() || raw == "" {
        return Ok(None);
    }
    id(raw.as_str().ok_or(BAD)?).map(Some)
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.edit_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(action).bind(key).bind(details.to_string()).execute(db).await?;
    Ok(())
}
async fn manager(db: &mut PgConnection, company: Option<&str>) -> Result<bool> {
    let manager: bool = sqlx::query_scalar("select manager from private.editor_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if let Some(org) = company {
        sqlx::query("select id from private.editor_companies where id=$1::text::uuid")
            .bind(org)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if !manager && !framework::ready(db, &[org.to_owned()]).await?.contains(org) {
            return Err(EditError::Framework);
        }
    } else if !manager {
        return Err(DENIED);
    }
    Ok(manager)
}

async fn snapshot(db: &mut PgConnection, org: &str, run: &str, only_access: bool) -> Result<Value> {
    let row=sqlx::query("select r.template_id::text,r.time_zone,r.delivery_type,r.venue,r.teaching_language,r.archived_at::text
        from private.editor_runs r join private.editor_client_drafts c on c.id=r.id
        where r.id=$1::text::uuid and r.organisation_id=$2::text::uuid")
        .bind(run).bind(org).fetch_optional(&mut *db).await?;
    if only_access {
        return Ok(json!(row.is_some()));
    }
    let row = row.ok_or(DENIED)?;
    let slots = sqlx::query_as::<_, (String, String, String)>(
        "select id::text,starts_at::text,ends_at::text from private.editor_slots s
        where course_run_id=$1::text::uuid order by s.starts_at,s.id limit 61",
    )
    .bind(run)
    .fetch_all(db)
    .await?;
    if slots.len() > 60 {
        return Err(BAD);
    }
    let mut sessions = Vec::new();
    for (key, a, b) in slots {
        sessions.push(json!({"id":key,"starts_at":instant(&a)?,"ends_at":instant(&b)?}));
    }
    let value = json!({"id":run,"template_id":row.try_get::<&str,_>("template_id")?,"organisation_id":org,
        "time_zone":row.try_get::<&str,_>("time_zone")?,"delivery_type":row.try_get::<&str,_>("delivery_type")?,
        "venue":row.try_get::<Option<&str>,_>("venue")?,"teaching_language":row.try_get::<Option<&str>,_>("teaching_language")?,
        "published":false,"archived_at":row.try_get::<Option<&str>,_>("archived_at")?.map(instant).transpose()?,
        "creation_origin":"company","course_sessions":sessions});
    let revision = format!("{:x}", Sha256::digest(canonical(&value).as_bytes()));
    Ok(json!({"run":value,"revision":revision}))
}

impl InvoiceRepository {
    pub async fn edit_course(
        &self,
        session: InvoiceSession,
        path: &str,
        body: &[u8],
    ) -> Result<Vec<u8>> {
        let (rpc, write) = match path {
            TEMPLATE => ("/rpc/save_course_template", true),
            RUN => ("/rpc/save_course_run", true),
            ACCESS => ("/rpc/company_course_draft_access", false),
            SNAPSHOT => ("/rpc/company_course_draft_snapshot", false),
            _ => return Err(BAD),
        };
        let mut tx = self.transaction(&session, false, rpc, write).await?;
        let result = if write {
            let args: Edit = arguments(body).ok_or(BAD)?;
            let key = args.p_id.as_deref().map(id).transpose()?;
            if !args.p_payload.is_object() {
                return Err(BAD);
            }
            if path == TEMPLATE {
                template::save(&mut tx, key, args.p_payload).await?
            } else {
                run::save(&mut tx, key, args.p_payload).await?
            }
        } else {
            let input: Snapshot = arguments(body).ok_or(BAD)?;
            snapshot(
                &mut tx,
                &id(&input.p_organisation_id)?,
                &id(&input.p_run_id)?,
                path == ACCESS,
            )
            .await?
        };
        tx.commit().await?;
        serde_json::to_vec(&result).map_err(|_| BAD)
    }
}

pub(super) async fn save_record(
    db: &mut PgConnection,
    key: &str,
    template: bool,
    values: Value,
) -> std::result::Result<(), ReadError> {
    persist_record(db, Some(key.to_owned()), template, values)
        .await
        .map(|_| ())
}
pub(super) async fn create_record(
    db: &mut PgConnection,
    template: bool,
    values: Value,
) -> std::result::Result<String, ReadError> {
    persist_record(db, None, template, values)
        .await?
        .as_str()
        .map(str::to_owned)
        .ok_or(ReadError::Invalid)
}
async fn persist_record(
    db: &mut PgConnection,
    id: Option<String>,
    template: bool,
    values: Value,
) -> std::result::Result<Value, ReadError> {
    let result = if template {
        template::save(db, id, values).await
    } else {
        run::save(db, id, values).await
    };
    result.map_err(|e| match e {
        EditError::Storage(e) => e,
        EditError::Locked => ReadError::Conflict,
        EditError::Framework => ReadError::Denied,
    })
}
