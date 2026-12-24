//! Private chat snapshots remain subject to the live room, retention,
//! hidden-message, attachment and protected-course access checks.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical, chat,
    chat_write, discussions, period::utc, records::instant,
};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap, HashSet};
mod dao;
mod drafts;
mod export;
pub(crate) mod import;
pub(crate) mod saved;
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ArchivesRoomInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Room {
    p_room_id: String,
}
fn uuid(s: &str) -> Result<String> {
    uuid_lower(s).map_err(|_| BAD)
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
    luminovia_domain::hex::encode_lower(&Sha256::digest(s.as_bytes()))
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
        local_context!(&mut *db, "archive_room" => &id).await?;
        let r = crate::invoice_repository::projection_dao::archives_room()
            .row_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        let observed = super::period::calendar_precision(jiff::Timestamp::now())?;
        // Reinstall after acquiring the archive lock. A concurrent change in
        // the room/default lifetime invalidates this scope rather than letting
        // a page mix two policies, including attachments and reply parents.
        let policy = luminovia_domain::chat_retention::Retention::at(observed, r.try_get("hours")?)
            .ok_or(INVALID)?;
        local_context!(db,
            "archive_hours" => policy.hours().to_string(),
            "archive_since" => policy.boundary(),
        )
        .await?;
        Ok(Self {
            id,
            actor: text(&r, "actor")?,
            installation: text(&r, "installation_id")?,
            kind: text(&r, "kind")?,
            title: super::chat_history::room_title(&r)?.to_owned(),
            observed: super::period::utc(observed),
        })
    }
    async fn lock(&self, db: &mut PgConnection, drafts: bool) -> Result<Self> {
        if self.kind == "participant_course" {
            discussions::lock_course_poster(db, &self.id).await?;
        }
        if !drafts {
            use crate::invoice_repository::row_dao;
            for query in [
                row_dao::archives_lock_room(),
                row_dao::archives_lock_member(),
            ] {
                query.optional(&mut *db).await?.ok_or(DENIED)?;
            }
        }
        crate::invoice_repository::row_dao::archives_lock_actor()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if drafts {
            crate::invoice_repository::row_dao::archives_lock_role()
                .drain(&mut *db)
                .await?;
        }
        let scope = if drafts {
            "chat-send:"
        } else {
            "chat-archive:"
        };
        crate::invoice_repository::context_dao::Lock::key(format!("{scope}{}", self.actor))
            .acquire(&mut *db)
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
    for r in crate::invoice_repository::projection_dao::archives_attachments_for_many_id(ids)
        .row_all(db)
        .await?
    {
        files.insert(text(&r,"id")?,json!({"name":text(&r,"original_name")?,"mime_type":text(&r,"mime_type")?,"size_bytes":r.try_get::<i64,_>("size_bytes")?}));
    }
    Ok(files)
}
async fn audit(db: &mut PgConnection, action: &str, id: &str) -> Result<()> {
    crate::invoice_repository::journal_dao::archives_write_audit(db, action, id).await?;
    Ok(())
}
