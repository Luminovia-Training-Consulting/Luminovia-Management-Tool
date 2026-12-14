use super::{
    BAD, CONFLICT, DENIED, INVALID, Result,
    allocation::{self, Input},
    context, hex_digest, id, lock,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Document {
    p_name: Option<String>,
    p_mime: Option<String>,
    p_size: Option<i64>,
    p_scope: Option<String>,
    p_kind: Option<String>,
    p_room_id: Option<String>,
    p_job_id: Option<String>,
    p_client_id: Option<String>,
    p_replace_id: Option<String>,
    p_owner_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Message {
    p_name: Option<String>,
    p_mime: Option<String>,
    p_size: Option<i64>,
    p_room_id: Option<String>,
    p_client_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contract {
    p_organisation_id: Option<String>,
    p_name: Option<String>,
    p_size: Option<i64>,
    p_client_id: Option<String>,
    p_sha256: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    p_name: Option<String>,
    p_mime: Option<String>,
    p_size: Option<i64>,
    p_client_id: Option<String>,
    p_sha256: Option<String>,
}

pub(super) async fn document(db: &mut PgConnection, form: Document) -> Result<Value> {
    let actor = allocation::actor(db).await?;
    let kind = form.p_kind.as_deref().ok_or(BAD)?;
    let scope = form.p_scope.as_deref().ok_or(BAD)?;
    if matches!(
        kind,
        "participant_submission"
            | "portfolio_evidence"
            | "scorm_package"
            | "h5p_package"
            | "expense_receipt"
            | "organisation_contract"
    ) {
        return Err(DENIED);
    }
    if !matches!(
        kind,
        "material" | "chat" | "cv" | "certificate" | "contract" | "invoice" | "avatar"
    ) {
        return Err(BAD);
    }
    let mime = form.p_mime.as_deref().ok_or(BAD)?;
    if kind == "invoice" && (scope != "personal" || mime != "application/pdf") {
        return Err(BAD);
    }
    let room = form.p_room_id.as_deref().map(id).transpose()?;
    let job = form.p_job_id.as_deref().map(id).transpose()?;
    let request = id(form.p_client_id.as_deref().ok_or(BAD)?)?;
    let replace = form.p_replace_id.as_deref().map(id).transpose()?;
    let owner = form.p_owner_id.as_deref().map(id).transpose()?;
    let input = Input {
        name: form.p_name.as_deref().ok_or(BAD)?,
        mime,
        size: form.p_size.ok_or(BAD)?,
        scope,
        kind,
        room: room.as_deref(),
        job: job.as_deref(),
        request: &request,
        replace: replace.as_deref(),
        owner: owner.as_deref(),
        message_only: false,
    };
    allocation::selection(db, &input, &actor).await?;
    if kind == "invoice" {
        sqlx::query("select id from private.reservation_invoice_profiles order by id for share")
            .fetch_all(&mut *db)
            .await?;
    }
    let course_message: bool = sqlx::query_scalar(
        "select exists(select from private.reservation_course_message_replacement)",
    )
    .fetch_one(&mut *db)
    .await?;
    if course_message {
        return Err(BAD);
    }
    let result = allocation::reserve(db, input, &actor, false).await?;
    if kind == "contract"
        && owner
            .as_deref()
            .is_some_and(|owner| owner != actor.id.as_str())
    {
        sqlx::query("insert into private.reservation_contract_delegate_audit(actor_id,action,resource_id,details)
            select auth.uid(),'document.contract_uploaded_on_behalf',document_id,$1::text::jsonb
            from private.reservation_scope where new_version is not null")
            .bind(serde_json::json!({"owner_id":owner,"version_id":result["version_id"],"status":result["status"]}).to_string())
            .execute(db).await?;
    }
    Ok(result)
}

pub(super) async fn message(db: &mut PgConnection, form: Message) -> Result<Value> {
    reserve_chat(db, form, false).await
}

pub(super) async fn course_message(db: &mut PgConnection, form: Message) -> Result<Value> {
    reserve_chat(db, form, true).await
}

async fn reserve_chat(db: &mut PgConnection, form: Message, course_only: bool) -> Result<Value> {
    let actor = allocation::actor(db).await?;
    let room = id(form.p_room_id.as_deref().ok_or(DENIED)?)?;
    let client = id(form.p_client_id.as_deref().ok_or(DENIED)?)?;
    let input = Input {
        name: form.p_name.as_deref().ok_or(BAD)?,
        mime: form.p_mime.as_deref().ok_or(BAD)?,
        size: form.p_size.ok_or(BAD)?,
        scope: "room",
        kind: "chat",
        room: Some(&room),
        job: None,
        request: &client,
        replace: None,
        owner: None,
        message_only: true,
    };
    allocation::selection(db, &input, &actor).await?;
    let course: bool =
        sqlx::query_scalar("select participant_course from private.reservation_room_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if course_only && !course {
        return Err(DENIED);
    }
    if course {
        context(db, "request.path", "/rpc/send_course_chat_message").await?;
        super::super::discussions::lock_course_poster(db, &room).await?;
        let path = if course_only {
            "/rpc/reserve_course_chat_document"
        } else {
            "/rpc/reserve_message_document"
        };
        context(db, "request.path", path).await?;
        context(db, "luminovia.resv_locked_room", &room).await?;
    }
    allocation::reserve(db, input, &actor, false).await
}

pub(super) async fn contract(db: &mut PgConnection, form: Contract) -> Result<Value> {
    let actor = allocation::actor(db).await?;
    let org = id(form.p_organisation_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.resv_organisation", &org).await?;
    let shared: bool =
        sqlx::query_scalar("select company_shared from private.reservation_contract_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let hash = form
        .p_sha256
        .as_deref()
        .filter(|value| hex_digest(value))
        .ok_or(BAD)?;
    let name = form.p_name.as_deref().ok_or(BAD)?;
    let size = form
        .p_size
        .filter(|v| (1..=104_857_600).contains(v))
        .ok_or(BAD)?;
    if !(1..=200).contains(&name.chars().count())
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return Err(BAD);
    }
    let client = id(form.p_client_id.as_deref().ok_or(BAD)?)?;
    let input = Input::personal(name, "application/pdf", size, "contract", &client);
    allocation::selection(db, &input, &actor).await?;
    sqlx::query("select pg_catalog.pg_advisory_xact_lock_shared(pg_catalog.hashtextextended('permanent-deletion',0))")
        .execute(&mut *db).await?;
    lock(
        db,
        "select id from private.reservation_write_actor for share",
    )
    .await?;
    sqlx::query("select role from private.reservation_write_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    if shared {
        lock(
            db,
            "select organisation_id from private.reservation_contract_membership for share",
        )
        .await?;
    }
    allocation::locks(db, &actor.id, &actor.id).await?;
    if let Some(prior) = allocation::previous(db).await? {
        let version: &str = prior.try_get("version_id")?;
        let binding = sqlx::query(
            "select organisation_id::text,shared_with_company,expected_sha256,document_ok
            from private.reservation_contract_prior where version_id=$1::text::uuid",
        )
        .bind(version)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(CONFLICT)?;
        if binding.try_get::<&str, _>("organisation_id")? != org
            || binding.try_get::<bool, _>("shared_with_company")? != shared
            || binding.try_get::<&str, _>("expected_sha256")? != hash
            || prior.try_get::<&str, _>("original_name")? != name
            || prior.try_get::<i64, _>("size_bytes")? != size
        {
            return Err(CONFLICT);
        }
        lock(
            db,
            "select id from private.reservation_contract_company for share",
        )
        .await?;
        if !binding.try_get::<bool, _>("document_ok")? {
            return Err(CONFLICT);
        }
        return allocation::receipt(&prior);
    }
    lock(
        db,
        "select id from private.reservation_contract_company for share",
    )
    .await?;
    let reservation = allocation::reserve(db, input, &actor, true).await?;
    let document = reservation["document_id"].as_str().ok_or(INVALID)?;
    let version = reservation["version_id"].as_str().ok_or(INVALID)?;
    sqlx::query(
        "insert into private.reservation_contract_binding
        (document_id,version_id,organisation_id,expected_sha256,shared_with_company)
        values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5)",
    )
    .bind(document)
    .bind(version)
    .bind(&org)
    .bind(hash)
    .bind(shared)
    .execute(&mut *db)
    .await?;
    sqlx::query("update private.reservation_contract_document set kind='organisation_contract'")
        .execute(db)
        .await?;
    Ok(reservation)
}

pub(super) async fn portfolio(db: &mut PgConnection, form: Evidence) -> Result<Value> {
    let name = form.p_name.as_deref().ok_or(BAD)?;
    let mime = form.p_mime.as_deref().ok_or(BAD)?;
    let size = form
        .p_size
        .filter(|v| (1..=10_485_760).contains(v))
        .ok_or(BAD)?;
    let hash = form
        .p_sha256
        .as_deref()
        .filter(|value| hex_digest(value))
        .ok_or(BAD)?;
    let client = id(form.p_client_id.as_deref().ok_or(BAD)?)?;
    let actor = allocation::actor(db).await?;
    if !actor.internal {
        lock(
            db,
            "select installation_id from private.reservation_write_installation for share",
        )
        .await?;
    }
    lock(
        db,
        "select id from private.reservation_write_actor for share",
    )
    .await?;
    let reservation = allocation::reserve(
        db,
        Input::personal(name, mime, size, "portfolio_evidence", &client),
        &actor,
        false,
    )
    .await?;
    let version = reservation["version_id"].as_str().ok_or(INVALID)?;
    context(db, "luminovia.resv_version", version).await?;
    sqlx::query(
        "insert into private.reservation_portfolio_binding(version_id,expected_sha256)
        values($1::text::uuid,$2) on conflict do nothing",
    )
    .bind(version)
    .bind(hash)
    .execute(&mut *db)
    .await?;
    let previous: String =
        sqlx::query_scalar("select expected_sha256 from private.reservation_portfolio_binding")
            .fetch_optional(db)
            .await?
            .ok_or(CONFLICT)?;
    if previous != hash {
        return Err(CONFLICT);
    }
    Ok(reservation)
}

/// Shared owner-only allocation for authenticated, resource-validated flows.
/// The database view binds the allowed kind to the current exact RPC.
pub(in crate::invoice_repository) async fn reserve_personal(
    db: &mut PgConnection,
    name: &str,
    mime: &str,
    size: i64,
    kind: &str,
    request: &str,
) -> Result<Value> {
    let actor = allocation::actor(db).await?;
    let request = id(request)?;
    allocation::reserve(
        db,
        Input::personal(name, mime, size, kind, &request),
        &actor,
        kind == "participant_submission",
    )
    .await
}

pub(in crate::invoice_repository) async fn reserve_expense_document(
    db: &mut PgConnection,
    name: &str,
    mime: &str,
    size: i64,
    request: &str,
) -> Result<Value> {
    reserve_personal(db, name, mime, size, "expense_receipt", request).await
}

/// Academy upload callers lock and authorize the course or room before
/// delegating a first reservation. Their purpose-specific retry remains theirs.
pub(in crate::invoice_repository) async fn allocate_academy_document(
    db: &mut PgConnection,
    name: &str,
    mime: &str,
    size: i64,
    room: Option<&str>,
    request: &str,
) -> Result<Value> {
    let actor = allocation::actor(db).await?;
    if actor.internal {
        return Err(DENIED);
    }
    let room = room.map(id).transpose()?;
    let request = id(request)?;
    let input = if let Some(room) = room.as_deref() {
        Input {
            name,
            mime,
            size,
            scope: "room",
            kind: "chat",
            room: Some(room),
            job: None,
            request: &request,
            replace: None,
            owner: None,
            message_only: true,
        }
    } else {
        Input::personal(name, mime, size, "material", &request)
    };
    allocation::reserve(db, input, &actor, true).await
}
