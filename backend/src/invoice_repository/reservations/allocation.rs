//! The shared quota, single-request receipt and version allocator.
use super::{BAD, CONFLICT, DENIED, INVALID, ReadError, Result, eligibility};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[path = "../../avatar_sql.rs"]
mod version_writer;

pub(super) struct Input<'a> {
    pub name: &'a str,
    pub mime: &'a str,
    pub size: i64,
    pub scope: &'a str,
    pub kind: &'a str,
    pub room: Option<&'a str>,
    pub job: Option<&'a str>,
    pub request: &'a str,
    pub replace: Option<&'a str>,
    pub owner: Option<&'a str>,
    pub message_only: bool,
}

impl<'a> Input<'a> {
    pub(super) fn personal(
        name: &'a str,
        mime: &'a str,
        size: i64,
        kind: &'a str,
        request: &'a str,
    ) -> Self {
        Self {
            name,
            mime,
            size,
            scope: "personal",
            kind,
            room: None,
            job: None,
            request,
            replace: None,
            owner: None,
            message_only: false,
        }
    }
    fn validate(&self, actor: &Actor) -> Result<()> {
        // The same validated MIME and byte count are written to both rows.
        // Neither a delegated upload nor a replacement may change ownership.
        if self.kind == "avatar" {
            if self.owner.is_some_and(|owner| owner != actor.id.as_str()) {
                return Err(DENIED);
            }
            if self.scope != "personal" || self.mime != "image/png" || self.size >= 1_000_000 {
                return Err(BAD);
            }
        }
        if !(1..=crate::upload_policy::MAX_FILE_SIZE as i64).contains(&self.size)
            || !(1..=200).contains(&self.name.chars().count())
            || self
                .name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return Err(BAD);
        }
        let safe = matches!(
            self.mime,
            "application/pdf"
                | "image/png"
                | "image/jpeg"
                | "image/webp"
                | "text/plain"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
                | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        );
        let archive =
            matches!(self.kind, "scorm_package" | "h5p_package") && self.mime == "application/zip";
        if !(safe || archive) {
            return Err(BAD);
        }
        match self.scope {
            "personal" if self.room.is_none() && self.job.is_none() => (),
            "room" if self.kind == "chat" && self.room.is_some() && self.job.is_none() => (),
            "job_before" | "job_after"
                if self.kind == "material" && self.job.is_some() && self.room.is_none() => {}
            "room" | "job_before" | "job_after" => return Err(DENIED),
            _ => return Err(BAD),
        }
        Ok(())
    }
}

pub(super) struct Actor {
    pub id: String,
    pub internal: bool,
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Actor> {
    let (id, internal) = sqlx::query_as("select id::text,internal from private.reservation_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(Actor { id, internal })
}

pub(super) async fn selection(
    db: &mut PgConnection,
    input: &Input<'_>,
    actor: &Actor,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.resv_owner',$1,true),set_config('luminovia.resv_scope',$2,true),
        set_config('luminovia.resv_kind',$3,true),set_config('luminovia.resv_room',$4,true),
        set_config('luminovia.resv_job',$5,true),set_config('luminovia.resv_client',$6,true),
        set_config('luminovia.resv_replace',$7,true),set_config('luminovia.resv_message_only',$8,true),
        set_config('luminovia.resv_document','',true),set_config('luminovia.resv_version','',true)")
        .bind(input.owner.unwrap_or(&actor.id)).bind(input.scope).bind(input.kind).bind(input.room.unwrap_or(""))
        .bind(input.job.unwrap_or("")).bind(input.request).bind(input.replace.unwrap_or(""))
        .bind(if input.message_only {"true"} else {"false"}).execute(db).await?;
    Ok(())
}

async fn advisory(db: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
        .bind(key)
        .execute(db)
        .await?;
    Ok(())
}

pub(super) async fn locks(db: &mut PgConnection, actor: &str, owner: &str) -> Result<()> {
    advisory(db, "documents-global-quota").await?;
    advisory(db, &format!("documents:{actor}")).await?;
    advisory(db, &format!("documents-quota:{owner}")).await
}

pub(super) async fn previous(db: &mut PgConnection) -> Result<Option<PgRow>> {
    Ok(sqlx::query(
        "select document_id::text,version_id::text,version,object_path,status,
        original_name,mime_type,size_bytes,owner_id::text,kind,scope,room_id::text,job_id::text,
        message_only,accessible from private.reservation_prior",
    )
    .fetch_optional(db)
    .await?)
}

pub(super) fn receipt(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "document_id":row.try_get::<&str,_>("document_id")?,
        "version_id":row.try_get::<&str,_>("version_id")?,
        "object_path":row.try_get::<&str,_>("object_path")?,
        "status":row.try_get::<&str,_>("status")?,
    }))
}

pub(super) async fn reserve(
    db: &mut PgConnection,
    input: Input<'_>,
    actor: &Actor,
    new_only: bool,
) -> Result<Value> {
    input.validate(actor)?;
    selection(db, &input, actor).await?;
    eligibility::require(db, &input, actor).await?;
    let owner = input.owner.unwrap_or(&actor.id);
    locks(db, &actor.id, owner).await?;
    if let Some(old) = previous(db).await? {
        if new_only {
            return Err(CONFLICT);
        }
        if input.message_only && !old.try_get::<bool, _>("message_only")? {
            return Err(BAD);
        }
        if !old.try_get::<bool, _>("accessible")? {
            return Err(DENIED);
        }
        let replacement_matches = old.try_get::<i32, _>("version")? == 1;
        let old_document: &str = old.try_get("document_id")?;
        if replacement_matches != input.replace.is_none()
            || input.replace.is_some_and(|p| p != old_document)
            || old.try_get::<&str, _>("owner_id")? != owner
            || old.try_get::<&str, _>("kind")? != input.kind
            || old.try_get::<&str, _>("scope")? != input.scope
            || old.try_get::<&str, _>("original_name")? != input.name
            || old.try_get::<&str, _>("mime_type")? != input.mime
            || old.try_get::<i64, _>("size_bytes")? != input.size
            || old.try_get::<Option<&str>, _>("room_id")? != input.room
            || old.try_get::<Option<&str>, _>("job_id")? != input.job
        {
            return Err(BAD);
        }
        return receipt(&old);
    }
    quota(db, input.size).await?;
    let document = match input.replace {
        Some(id) => id.to_owned(),
        None => crate::invoice_repository::request_keys::fresh()?,
    };
    let version_id = crate::invoice_repository::request_keys::fresh()?;
    sqlx::query(
        "select set_config('luminovia.resv_document',$1,true),
        set_config('luminovia.resv_version',$2,true),
        set_config('luminovia.resv_checked_mime',$3,true),
        set_config('luminovia.resv_checked_size',$4,true)",
    )
    .bind(&document)
    .bind(&version_id)
    .bind(input.mime)
    .bind(input.size.to_string())
    .execute(&mut *db)
    .await?;
    let version = if input.replace.is_some() {
        let row=sqlx::query(
            "select scope,kind,room_id::text,job_id::text,uploaded_by::text from private.reservation_replace_row for update",
        ).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if input.kind == "avatar" && row.try_get::<&str, _>("uploaded_by")? != actor.id.as_str() {
            return Err(DENIED);
        }
        if row.try_get::<&str, _>("scope")? != input.scope
            || row.try_get::<&str, _>("kind")? != input.kind
            || row.try_get::<Option<&str>, _>("room_id")? != input.room
            || row.try_get::<Option<&str>, _>("job_id")? != input.job
        {
            return Err(BAD);
        }
        let mut head = None;
        let mut bound = false;
        super::super::period::bounded_rows(
            db,
            sqlx::query("select version,contract_bound from private.reservation_versions limit $1"),
            |row| {
                head = head.max(Some(row.try_get::<i32, _>("version")?));
                bound |= row.try_get::<bool, _>("contract_bound")?;
                Ok(())
            },
        )
        .await?;
        let previous = head.ok_or(INVALID)?;
        // Every binding fixes the version, including a pending review.
        if bound {
            return Err(CONFLICT);
        }
        sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT)
            .bind(input.name).bind(input.mime).bind(input.size).execute(&mut *db).await?;
        previous.checked_add(1).ok_or(INVALID)?
    } else {
        sqlx::query(
            crate::invoice_repository::business_activity::CREATED_RESERVATION_WRITE_DOCUMENT,
        )
        .bind(&document)
        .bind(owner)
        .bind(input.scope)
        .bind(input.kind)
        .bind(input.room)
        .bind(input.job)
        .bind(input.name)
        .bind(input.mime)
        .bind(input.size)
        .bind(input.request)
        .bind(input.message_only)
        .execute(&mut *db)
        .await?;
        1
    };
    let path = format!("{}/{document}/{version_id}", actor.id);
    sqlx::query(version_writer::INSERT_VERSION)
        .bind(&version_id)
        .bind(&document)
        .bind(version)
        .bind(&path)
        .bind(input.name)
        .bind(input.mime)
        .bind(input.size)
        .bind(input.request)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_RESERVATION_WRITE_DOCUMENT_2,
    )
    .bind(&version_id)
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::admin_activity::RESERVATION_WRITE_AUDIT)
        .bind(&document)
        .bind(json!({"version":version,"scope":input.scope}).to_string())
        .execute(db)
        .await?;
    Ok(
        json!({"document_id":document,"version_id":version_id,"object_path":path,"status":"quarantined"}),
    )
}

async fn quota(db: &mut PgConnection, size: i64) -> Result<()> {
    let nth:Option<String>=sqlx::query_scalar("select created_at::text from private.reservation_recent order by created_at desc offset 9 limit 1").fetch_optional(&mut *db).await?;
    if crate::invoice_repository::period::reached(jiff::Timestamp::now(), nth.as_deref(), 60)? {
        return Err(ReadError::RateLimited);
    }
    let (owner_max,total_max):(i64,i64)=sqlx::query_as(
        "select owner_quota_bytes,total_quota_bytes from private.reservation_write_limits for share",
    ).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let licensed: Option<i64> =
        sqlx::query_scalar("select licensed_limit from private.reservation_usage")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    use crate::invoice_repository::storage_usage::{self, Scope};
    let remaining = |limit: i64| {
        limit
            .checked_sub(size)
            .filter(|x| *x >= 0)
            .ok_or(ReadError::RateLimited)
    };
    storage_usage::bytes(
        db,
        Scope::Reservation {
            owner: remaining(owner_max)?,
            total: remaining(total_max.min(licensed.unwrap_or(total_max)))?,
        },
    )
    .await?;
    Ok(())
}
