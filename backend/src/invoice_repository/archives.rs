//! Private chat snapshots remain subject to the live room, retention,
//! hidden-message, attachment and protected-course access checks.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical, chat,
    chat_write, discussions, parse_uuid_bytes, period::utc, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap, HashSet};
mod drafts;
mod export;
mod import;
mod saved;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const MAX_BYTES: usize = 8388608;
const HISTORY: &str = "luminovia.chat.history";
const ARCHIVE: &str = "luminovia.chat.archive";
super::api_routes::api_routes! {
 ARCHIVES_ROUTES,ArchivesRequest,archives;
 Export(Room),"export_chat_archive",false,export::archive;
 History(export::Page),"export_chat_history",false,export::history;
 Import(import::Upload),"import_chat_archive",true,import::upload;
 Drafts(drafts::Batch),"import_chat_message_drafts",true,drafts::batch;
 List(Room),"list_chat_archives",false,saved::list;
 Read(saved::Read),"read_chat_archive",false,saved::read;
 Delete(saved::Delete),"delete_chat_archive",true,saved::remove;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    p_room_id: String,
}
fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(row: &PgRow, key: &str) -> Result<String> {
    Ok(row.try_get(key)?)
}
fn time(row: &PgRow, key: &str) -> Result<String> {
    instant(&text(row, key)?)
}
fn optional_time(row: &PgRow, key: &str) -> Result<Option<String>> {
    row.try_get::<Option<String>, _>(key)?
        .as_deref()
        .map(instant)
        .transpose()
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn version(s: &str) -> Result<i32> {
    let (prefix, hash) = s
        .strip_prefix("chat-hmac-v")
        .and_then(|s| s.split_once(':'))
        .ok_or(CONFLICT)?;
    if prefix.starts_with('0')
        || prefix.len() > 6
        || !prefix.bytes().all(|b| b.is_ascii_digit())
        || hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(CONFLICT);
    }
    prefix.parse().map_err(|_| CONFLICT)
}
struct Scope {
    id: String,
    actor: String,
    installation: String,
    kind: String,
    title: String,
    observed: String,
}
impl Scope {
    async fn load(db: &mut PgConnection, id: &str) -> Result<Self> {
        let id = uuid(id)?;
        sqlx::query("select set_config('luminovia.archive_room',$1,true)")
            .bind(&id)
            .execute(&mut *db)
            .await?;
        let r=sqlx::query("select actor::text,installation_id::text,kind::text,title,hours::int,now()::text as observed from private.archives_room").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let observed = time(&r, "observed")?;
        // Reinstall after acquiring the archive lock. A concurrent change in
        // the room/default lifetime invalidates this scope rather than letting
        // a page mix two policies, including attachments and reply parents.
        let policy = crate::chat_retention::Retention::at(
            super::period::stamp(&observed)?,
            r.try_get("hours")?,
        )
        .ok_or(INVALID)?;
        sqlx::query("select set_config('luminovia.archive_hours',$1,true),set_config('luminovia.archive_since',$2,true)")
        .bind(policy.hours().to_string()).bind(policy.boundary()).execute(db).await?;
        Ok(Self {
            id,
            actor: text(&r, "actor")?,
            installation: text(&r, "installation_id")?,
            kind: text(&r, "kind")?,
            title: r.try_get::<Option<String>, _>("title")?.unwrap_or_default(),
            observed,
        })
    }
    async fn lock(&self, db: &mut PgConnection, drafts: bool) -> Result<Self> {
        if self.kind == "participant_course" {
            discussions::lock_course_poster(db, &self.id).await?;
        }
        if !drafts {
            for sql in [
                "select id from private.archives_lock_room for share",
                "select user_id from private.archives_lock_member for share",
            ] {
                sqlx::query(sql)
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(DENIED)?;
            }
        }
        sqlx::query("select id from private.archives_lock_actor for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if drafts {
            sqlx::query("select user_id from private.archives_lock_role order by role for share")
                .fetch_all(&mut *db)
                .await?;
        }
        let scope = if drafts {
            "chat-send:"
        } else {
            "chat-archive:"
        };
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("{scope}{}", self.actor))
            .execute(&mut *db)
            .await?;
        let current = Self::load(db, &self.id).await?;
        if self.kind != current.kind || self.actor != current.actor {
            return Err(CONFLICT);
        }
        Ok(current)
    }
    async fn proof(
        &self,
        db: &mut PgConnection,
        purpose: &str,
        hash: &str,
        key: Option<i32>,
    ) -> Result<String> {
        let data = format!(
            "chat-archive:{purpose}:v1:{}:{}:{hash}",
            self.installation, self.id
        );
        chat::fingerprint(db, &self.actor, &data, key).await
    }
}

async fn attachments(db: &mut PgConnection, ids: &[String]) -> Result<HashMap<String, Value>> {
    let mut files = HashMap::new();
    for r in sqlx::query("select id::text,original_name,mime_type,size_bytes::bigint from private.archives_attachments where id=any($1::text[]::uuid[])").bind(ids).fetch_all(db).await?{
 files.insert(text(&r,"id")?,json!({"name":text(&r,"original_name")?,"mime_type":text(&r,"mime_type")?,"size_bytes":r.try_get::<i64,_>("size_bytes")?}));
 }
    Ok(files)
}
async fn audit(db: &mut PgConnection, action: &str, id: &str) -> Result<()> {
    sqlx::query(crate::admin_activity::ARCHIVES_WRITE_AUDIT)
        .bind(action)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}
