//! Typed SeaQuery data access for Wave 7B platform compliance endpoints:
//! webhook dead-letter queue listing/replay, self-scoped GDPR export reads,
//! deletion request audit logging, and `auth.sessions` listing/revocation.

use super::{
    InvoiceRepository, InvoiceSession, ReadError,
    builder::{auth_uid, statement, text, uuid, uuid_set},
    records::instant,
    session_dao,
};
use luminovia_domain::{
    Assurance,
    identifiers::{parse_uuid_bytes, uuid_lower},
};
use sea_query::{
    DeleteStatement, Expr, ExprTrait, Func, InsertStatement, Keyword, Order, Query,
    SelectStatement, UpdateStatement,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum number of failed webhook deliveries returned per DLQ listing call.
pub const MAX_DLQ_LIST_LIMIT: usize = 100;
/// Default number of failed webhook deliveries returned when `limit` is omitted.
pub const DEFAULT_DLQ_LIST_LIMIT: usize = 50;
/// Maximum number of failed webhook deliveries replayed in one request.
pub const MAX_DLQ_REPLAY_IDS: usize = 50;

const MAX_GDPR_NOTIFICATIONS: u64 = 200;
const MAX_AUTH_SESSIONS: u64 = 50;
const HOOKS_PAGE_LIMIT: u64 = 250;
const MAX_HOOKS_TOTAL: usize = 1000;
const REQUEST_TIMEOUT_MS: &str = "3000ms";
const WEBHOOK_LIST_PATH: &str = "/rpc/company_course_webhook_list";
const SELF_PROFILE_PATH: &str = "/rpc/account_me";
const WEBHOOK_QUEUE_CHANNEL: &str = "luminovia_webhook_queue";
const AUTH_REVOKE_CHANNEL: &str = "luminovia_auth_revoke";

/// Failed webhook delivery row exposed to authorized company webhook admins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookDlqEntry {
    pub id: String,
    pub subscription_id: String,
    pub event_id: String,
    pub event_type: String,
    pub occurred_at: String,
    pub available_at: String,
    pub attempts: i32,
    pub state: String,
}

/// Outcome of attempting to requeue failed webhook deliveries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookDlqReplayOutcome {
    pub replayed_count: u64,
    pub replayed_ids: Vec<String>,
    pub notified: bool,
}

/// Active session descriptor returned by `auth_sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSessionEntry {
    pub id: String,
    pub current: bool,
    pub aal: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub not_after: Option<String>,
}

/// Result of listing sessions for the authenticated actor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSessionsOutcome {
    pub source: &'static str,
    pub current_session_id: String,
    pub sessions: Vec<AuthSessionEntry>,
}

/// Result of attempting to revoke caller-owned sessions in `auth.sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthSessionRevokeOutcome {
    pub db_revoked_count: u64,
    pub db_supported: bool,
    pub notified: bool,
}

/// Safe, non-leaky error categories returned by compliance DAO methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComplianceDaoError {
    Denied,
    BadRequest,
    DlqReplayUnavailable,
    Unavailable,
}

fn assurance_label(assurance: Assurance) -> &'static str {
    match assurance {
        Assurance::Aal1 => "aal1",
        Assurance::Aal2 => "aal2",
    }
}

fn map_read_error(error: ReadError) -> ComplianceDaoError {
    match error {
        ReadError::Denied | ReadError::AuthenticatorRequired | ReadError::PasswordSetup => {
            ComplianceDaoError::Denied
        }
        ReadError::BadRequest | ReadError::Invalid => ComplianceDaoError::BadRequest,
        _ => ComplianceDaoError::Unavailable,
    }
}

fn map_dlq_sqlstate(code: Option<&str>) -> ComplianceDaoError {
    match code {
        Some("40001" | "55P03" | "08006" | "08003" | "08001") => ComplianceDaoError::Unavailable,
        Some("42501" | "42P01" | "42703") => ComplianceDaoError::DlqReplayUnavailable,
        _ => ComplianceDaoError::DlqReplayUnavailable,
    }
}

fn map_dlq_write_error(error: &sqlx::Error) -> ComplianceDaoError {
    map_dlq_sqlstate(error.as_database_error().and_then(|e| e.code()).as_deref())
}

fn session_claims(session: &InvoiceSession) -> Result<String, ComplianceDaoError> {
    parse_uuid_bytes(&session.session_id).map_err(|_| ComplianceDaoError::Denied)?;
    let actor = session.actor.to_string();
    Ok(json!({
        "sub": actor,
        "role": "authenticated",
        "aal": assurance_label(session.assurance),
        "session_id": session.session_id,
    })
    .to_string())
}

fn normalize_uuid(raw: &str) -> Result<String, ComplianceDaoError> {
    uuid_lower(raw.trim()).map_err(|_| ComplianceDaoError::BadRequest)
}

fn normalize_delivery_ids(raw_ids: &[String]) -> Result<Vec<String>, ComplianceDaoError> {
    if raw_ids.len() > MAX_DLQ_REPLAY_IDS {
        return Err(ComplianceDaoError::BadRequest);
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(raw_ids.len());
    for raw in raw_ids {
        let id = normalize_uuid(raw)?;
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    Ok(out)
}

fn format_optional_instant(raw: Option<String>) -> Option<String> {
    raw.map(|value| instant(&value).unwrap_or(value))
}

fn hooks_query(subscription_id: Option<&str>, after_id: Option<&str>) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .from(("private", "integration_hooks"))
        .order_by("id", Order::Asc)
        .limit(HOOKS_PAGE_LIMIT);
    if let Some(sub_id) = subscription_id {
        query.and_where(Expr::col("id").eq(uuid(sub_id)));
    }
    if let Some(cursor) = after_id {
        query.and_where(Expr::col("id").gt(uuid(cursor)));
    }
    query
}

fn webhook_admin_check_query() -> SelectStatement {
    let mut query = Query::select();
    query
        .expr(Expr::val(1_i32))
        .from(("private", "integration_company"))
        .and_where(Expr::col("administrator").eq(true))
        .limit(1);
    query
}

fn dlq_list_query(hook_ids: &[String], limit: usize) -> SelectStatement {
    let capped = u64::try_from(limit.clamp(1, MAX_DLQ_LIST_LIMIT))
        .unwrap_or(u64::try_from(MAX_DLQ_LIST_LIMIT).unwrap_or(100));
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .expr_as(text("subscription_id"), "subscription_id")
        .expr_as(text("event_id"), "event_id")
        .column("event_type")
        .expr_as(text("occurred_at"), "occurred_at")
        .expr_as(text("available_at"), "available_at")
        .expr_as(Expr::col("attempts").cast_as("int"), "attempts")
        .column("state")
        .from(("private", "integration_deliveries"))
        .and_where(Expr::col("state").eq("failed"))
        .and_where(uuid_set("subscription_id", hook_ids))
        .order_by("occurred_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(capped);
    query
}

fn dlq_candidate_ids_query(
    hook_ids: &[String],
    delivery_ids: &[String],
    limit: usize,
) -> SelectStatement {
    let capped = u64::try_from(limit.clamp(1, MAX_DLQ_REPLAY_IDS))
        .unwrap_or(u64::try_from(MAX_DLQ_REPLAY_IDS).unwrap_or(50));
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .from(("private", "integration_deliveries"))
        .and_where(Expr::col("state").eq("failed"))
        .and_where(uuid_set("subscription_id", hook_ids))
        .order_by("occurred_at", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(capped);
    if !delivery_ids.is_empty() {
        query.and_where(uuid_set("id", delivery_ids));
    }
    query
}

fn dlq_replay_update_query(target_ids: &[String]) -> UpdateStatement {
    let mut query = Query::update();
    query
        .table(("private", "integration_dlq_deliveries"))
        .value("state", "pending")
        .value("attempts", 0_i32)
        .value("lease_token", Expr::Keyword(Keyword::Null))
        .value("available_at", Func::cust("now"))
        .and_where(uuid_set("id", target_ids))
        .and_where(Expr::col("state").eq("failed"))
        .returning(Query::returning().expr(text("id")));
    query
}

fn profile_query() -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .columns(["display_name", "bio_de", "bio_en", "phone", "time_zone"])
        .expr_as(text("locale"), "locale")
        .column("active")
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(auth_uid()))
        .limit(1);
    query
}

fn roles_query() -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("role"), "role")
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").eq(auth_uid()))
        .order_by("role", Order::Asc)
        .limit(32);
    query
}

fn notifications_query() -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .column("kind")
        .expr_as(text("resource_id"), "resource_id")
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("read_at"), "read_at")
        .from(("public", "notifications"))
        .and_where(Expr::col("user_id").eq(auth_uid()))
        .order_by("created_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(MAX_GDPR_NOTIFICATIONS);
    query
}

fn gdpr_deletion_audit_query(request_id: &str, details_json: String) -> InsertStatement {
    let mut query = Query::insert();
    query
        .into_table(("public", "audit_events"))
        .columns(["actor_id", "action", "resource_id", "details"])
        .values_panic([
            auth_uid(),
            Expr::Constant("gdpr.deletion_requested".into()),
            uuid(request_id),
            Expr::val(details_json).cast_as("text").cast_as("jsonb"),
        ]);
    query
}

fn auth_sessions_list_query() -> SelectStatement {
    let not_after = Expr::col("not_after");
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .expr_as(text("aal"), "aal")
        .expr_as(text("created_at"), "created_at")
        .expr_as(text("updated_at"), "updated_at")
        .expr_as(text("not_after"), "not_after")
        .from(("auth", "sessions"))
        .and_where(Expr::col("user_id").eq(auth_uid()))
        .and_where(
            not_after
                .clone()
                .is_null()
                .or(not_after.gt(Func::cust("now"))),
        )
        .order_by("updated_at", Order::Desc)
        .order_by("id", Order::Asc)
        .limit(MAX_AUTH_SESSIONS);
    query
}

fn auth_sessions_delete_query(
    current_session_id: &str,
    target_session_id: Option<&str>,
    revoke_others: bool,
) -> DeleteStatement {
    let mut query = Query::delete();
    query
        .from_table(("auth", "sessions"))
        .and_where(Expr::col("user_id").eq(auth_uid()));
    if let Some(target_id) = target_session_id {
        query.and_where(Expr::col("id").eq(uuid(target_id)));
    } else if revoke_others {
        query.and_where(Expr::col("id").ne(uuid(current_session_id)));
    }
    query.returning(Query::returning().expr(text("id")));
    query
}

async fn authorize_company_hooks(
    db: &mut PgConnection,
    company_id: &str,
    subscription_id: Option<&str>,
) -> Result<Vec<String>, ComplianceDaoError> {
    super::context_dao::named(db, "luminovia.integration_company", company_id)
        .await
        .map_err(|_| ComplianceDaoError::Unavailable)?;

    let (admin_sql, admin_args) = statement(&webhook_admin_check_query());
    let is_admin: Option<i32> = sqlx::query_scalar_with(admin_sql, admin_args)
        .fetch_optional(&mut *db)
        .await
        .map_err(|err| map_read_error(ReadError::from(err)))?;
    if is_admin != Some(1) {
        return Err(ComplianceDaoError::Denied);
    }

    let mut hook_ids = Vec::new();
    let mut after_id: Option<String> = None;
    let page_size = usize::try_from(HOOKS_PAGE_LIMIT).unwrap_or(250);
    loop {
        let (hooks_sql, hooks_args) = statement(&hooks_query(subscription_id, after_id.as_deref()));
        let page: Vec<String> = sqlx::query_scalar_with(hooks_sql, hooks_args)
            .fetch_all(&mut *db)
            .await
            .map_err(|err| map_read_error(ReadError::from(err)))?;
        let fetched = page.len();
        if fetched == 0 {
            break;
        }
        let next_cursor = page.last().cloned();
        let remaining = MAX_HOOKS_TOTAL.saturating_sub(hook_ids.len());
        hook_ids.extend(page.into_iter().take(remaining));
        if subscription_id.is_some() || fetched < page_size || hook_ids.len() >= MAX_HOOKS_TOTAL {
            break;
        }
        after_id = next_cursor;
    }
    Ok(hook_ids)
}

pub(super) async fn list_webhook_dlq(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
    company_id: &str,
    subscription_id: Option<&str>,
    limit: usize,
) -> Result<Vec<WebhookDlqEntry>, ComplianceDaoError> {
    let company = normalize_uuid(company_id)?;
    let sub_id = subscription_id.map(normalize_uuid).transpose()?;
    if !(1..=MAX_DLQ_LIST_LIMIT).contains(&limit) {
        return Err(ComplianceDaoError::BadRequest);
    }

    let mut tx = repo
        .scoped(session, false, WEBHOOK_LIST_PATH)
        .await
        .map_err(map_read_error)?;
    let hook_ids = authorize_company_hooks(&mut tx, &company, sub_id.as_deref()).await?;
    if hook_ids.is_empty() {
        let _ = tx.commit().await;
        return Ok(Vec::new());
    }

    let (sql, args) = statement(&dlq_list_query(&hook_ids, limit));
    let rows = sqlx::query_with(sql, args)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| map_read_error(ReadError::from(err)))?;
    tx.commit()
        .await
        .map_err(|err| map_read_error(ReadError::from(err)))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let occurred_raw: String = row
            .try_get("occurred_at")
            .map_err(|_| ComplianceDaoError::Unavailable)?;
        let available_raw: String = row
            .try_get("available_at")
            .map_err(|_| ComplianceDaoError::Unavailable)?;
        items.push(WebhookDlqEntry {
            id: row
                .try_get("id")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
            subscription_id: row
                .try_get("subscription_id")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
            event_id: row
                .try_get("event_id")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
            event_type: row
                .try_get("event_type")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
            occurred_at: instant(&occurred_raw).unwrap_or(occurred_raw),
            available_at: instant(&available_raw).unwrap_or(available_raw),
            attempts: row
                .try_get("attempts")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
            state: row
                .try_get("state")
                .map_err(|_| ComplianceDaoError::Unavailable)?,
        });
    }
    Ok(items)
}

pub(super) async fn replay_webhook_dlq(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
    company_id: &str,
    subscription_id: Option<&str>,
    delivery_ids: &[String],
) -> Result<WebhookDlqReplayOutcome, ComplianceDaoError> {
    let company = normalize_uuid(company_id)?;
    let sub_id = subscription_id.map(normalize_uuid).transpose()?;
    let normalized_ids = normalize_delivery_ids(delivery_ids)?;
    if sub_id.is_none() && normalized_ids.is_empty() {
        return Err(ComplianceDaoError::BadRequest);
    }

    let Some(writer) = repo.writer.as_ref() else {
        let mut read_tx = repo
            .scoped(session, false, WEBHOOK_LIST_PATH)
            .await
            .map_err(map_read_error)?;
        let _ = authorize_company_hooks(&mut read_tx, &company, sub_id.as_deref()).await?;
        let _ = read_tx.commit().await;
        return Err(ComplianceDaoError::DlqReplayUnavailable);
    };

    let claims = session_claims(session)?;
    let mut tx = session_dao::begin_request(
        writer,
        session_dao::Isolation::Fresh,
        REQUEST_TIMEOUT_MS,
        claims,
        WEBHOOK_LIST_PATH,
    )
    .await
    .map_err(|err| map_dlq_write_error(&err))?;

    let hook_ids = authorize_company_hooks(&mut tx, &company, sub_id.as_deref()).await?;
    if hook_ids.is_empty() {
        let _ = tx.commit().await;
        return Ok(WebhookDlqReplayOutcome {
            replayed_count: 0,
            replayed_ids: Vec::new(),
            notified: false,
        });
    }

    let (candidate_sql, candidate_args) = statement(&dlq_candidate_ids_query(
        &hook_ids,
        &normalized_ids,
        MAX_DLQ_REPLAY_IDS,
    ));
    let target_ids: Vec<String> = sqlx::query_scalar_with(candidate_sql, candidate_args)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| map_read_error(ReadError::from(err)))?;

    if target_ids.is_empty() {
        tx.commit().await.map_err(|err| map_dlq_write_error(&err))?;
        return Ok(WebhookDlqReplayOutcome {
            replayed_count: 0,
            replayed_ids: Vec::new(),
            notified: false,
        });
    }

    let (update_sql, update_args) = statement(&dlq_replay_update_query(&target_ids));
    let replayed_ids: Vec<String> = sqlx::query_scalar_with(update_sql, update_args)
        .fetch_all(&mut *tx)
        .await
        .map_err(|err| map_dlq_write_error(&err))?;

    let notified = if replayed_ids.is_empty() {
        false
    } else {
        crate::storage::emit_pg_notify(&mut tx, WEBHOOK_QUEUE_CHANNEL, "dlq_replay")
            .await
            .is_ok()
    };

    tx.commit().await.map_err(|err| map_dlq_write_error(&err))?;

    Ok(WebhookDlqReplayOutcome {
        replayed_count: u64::try_from(replayed_ids.len()).unwrap_or(0),
        replayed_ids,
        notified,
    })
}

async fn open_self_read_tx(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
) -> Option<sqlx::Transaction<'static, sqlx::Postgres>> {
    let claims = session_claims(session).ok()?;
    session_dao::begin_request(
        &repo.reader,
        session_dao::Isolation::Read,
        REQUEST_TIMEOUT_MS,
        claims,
        SELF_PROFILE_PATH,
    )
    .await
    .ok()
}

pub(super) async fn collect_gdpr_self_export_sections(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
) -> BTreeMap<String, Value> {
    let mut sections = BTreeMap::new();

    // Run each self-scoped query in its own snapshot transaction so missing
    // grants on optional tables cannot abort unrelated export sections.
    let profile = read_self_profile(repo, session).await;
    let roles = read_self_roles(repo, session).await;
    let notifications = read_self_notifications(repo, session).await;

    sections.insert("profile".to_owned(), profile);
    sections.insert("roles".to_owned(), roles);
    sections.insert("notifications".to_owned(), notifications);
    sections.insert("consents".to_owned(), json!([]));
    sections
}

async fn read_self_profile(repo: &InvoiceRepository, session: &InvoiceSession) -> Value {
    let Some(mut tx) = open_self_read_tx(repo, session).await else {
        return json!({});
    };
    let (sql, args) = statement(&profile_query());
    let row = match sqlx::query_with(sql, args).fetch_optional(&mut *tx).await {
        Ok(Some(row)) => row,
        _ => return json!({}),
    };
    let _ = tx.commit().await;
    json!({
        "id": row.try_get::<Option<String>, _>("id").ok().flatten(),
        "display_name": row.try_get::<Option<String>, _>("display_name").ok().flatten(),
        "bio_de": row.try_get::<Option<String>, _>("bio_de").ok().flatten(),
        "bio_en": row.try_get::<Option<String>, _>("bio_en").ok().flatten(),
        "phone": row.try_get::<Option<String>, _>("phone").ok().flatten(),
        "time_zone": row.try_get::<Option<String>, _>("time_zone").ok().flatten(),
        "locale": row.try_get::<Option<String>, _>("locale").ok().flatten(),
        "active": row.try_get::<Option<bool>, _>("active").ok().flatten(),
    })
}

async fn read_self_roles(repo: &InvoiceRepository, session: &InvoiceSession) -> Value {
    let Some(mut tx) = open_self_read_tx(repo, session).await else {
        return json!([]);
    };
    let (sql, args) = statement(&roles_query());
    let roles: Vec<String> = match sqlx::query_scalar_with(sql, args).fetch_all(&mut *tx).await {
        Ok(rows) => rows,
        Err(_) => return json!([]),
    };
    let _ = tx.commit().await;
    json!(roles)
}

async fn read_self_notifications(repo: &InvoiceRepository, session: &InvoiceSession) -> Value {
    let Some(mut tx) = open_self_read_tx(repo, session).await else {
        return json!([]);
    };
    let (sql, args) = statement(&notifications_query());
    let rows = match sqlx::query_with(sql, args).fetch_all(&mut *tx).await {
        Ok(rows) => rows,
        Err(_) => return json!([]),
    };
    let _ = tx.commit().await;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let created_at = format_optional_instant(
            row.try_get::<Option<String>, _>("created_at")
                .ok()
                .flatten(),
        );
        let read_at =
            format_optional_instant(row.try_get::<Option<String>, _>("read_at").ok().flatten());
        entries.push(json!({
            "id": row.try_get::<Option<String>, _>("id").ok().flatten(),
            "kind": row.try_get::<Option<String>, _>("kind").ok().flatten(),
            "resource_id": row.try_get::<Option<String>, _>("resource_id").ok().flatten(),
            "created_at": created_at,
            "read_at": read_at,
        }));
    }
    Value::Array(entries)
}

pub(super) async fn record_gdpr_deletion_audit(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
    request_id: &str,
    confirmation_phrase: &str,
    reason_chars: usize,
) -> bool {
    let Ok(req_id) = normalize_uuid(request_id) else {
        return false;
    };
    let Some(writer) = repo.writer.as_ref() else {
        return false;
    };
    let Ok(claims) = session_claims(session) else {
        return false;
    };
    let Ok(mut tx) = session_dao::begin_request(
        writer,
        session_dao::Isolation::Fresh,
        REQUEST_TIMEOUT_MS,
        claims,
        SELF_PROFILE_PATH,
    )
    .await
    else {
        return false;
    };
    let details = json!({
        "confirmation": confirmation_phrase,
        "reason_present": reason_chars > 0,
        "reason_chars": reason_chars,
        "status": "pending_review",
    })
    .to_string();
    let (sql, args) = statement(&gdpr_deletion_audit_query(&req_id, details));
    if sqlx::query_with(sql, args).execute(&mut *tx).await.is_err() {
        return false;
    }
    tx.commit().await.is_ok()
}

fn current_only_outcome(session: &InvoiceSession) -> AuthSessionsOutcome {
    AuthSessionsOutcome {
        source: "current_only",
        current_session_id: session.session_id.clone(),
        sessions: vec![AuthSessionEntry {
            id: "current".to_owned(),
            current: true,
            aal: Some(assurance_label(session.assurance).to_owned()),
            created_at: None,
            updated_at: None,
            not_after: None,
        }],
    }
}

pub(super) async fn list_auth_sessions(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
) -> AuthSessionsOutcome {
    let Some(mut tx) = open_self_read_tx(repo, session).await else {
        return current_only_outcome(session);
    };
    let (sql, args) = statement(&auth_sessions_list_query());
    let rows = match sqlx::query_with(sql, args).fetch_all(&mut *tx).await {
        Ok(rows) => rows,
        Err(_) => return current_only_outcome(session),
    };
    let _ = tx.commit().await;

    let current_lower = session.session_id.to_ascii_lowercase();
    let mut sessions = Vec::with_capacity(rows.len());
    for row in rows {
        let Ok(id) = row.try_get::<String, _>("id") else {
            continue;
        };
        sessions.push(AuthSessionEntry {
            current: id.to_ascii_lowercase() == current_lower,
            id,
            aal: row.try_get::<Option<String>, _>("aal").ok().flatten(),
            created_at: format_optional_instant(
                row.try_get::<Option<String>, _>("created_at")
                    .ok()
                    .flatten(),
            ),
            updated_at: format_optional_instant(
                row.try_get::<Option<String>, _>("updated_at")
                    .ok()
                    .flatten(),
            ),
            not_after: format_optional_instant(
                row.try_get::<Option<String>, _>("not_after").ok().flatten(),
            ),
        });
    }
    if sessions.is_empty() {
        return current_only_outcome(session);
    }
    AuthSessionsOutcome {
        source: "auth_sessions",
        current_session_id: session.session_id.clone(),
        sessions,
    }
}

pub(super) async fn revoke_auth_sessions(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
    target_session_id: Option<&str>,
    revoke_others: bool,
) -> AuthSessionRevokeOutcome {
    let Some(writer) = repo.writer.as_ref() else {
        return AuthSessionRevokeOutcome {
            db_revoked_count: 0,
            db_supported: false,
            notified: false,
        };
    };
    let Ok(claims) = session_claims(session) else {
        return AuthSessionRevokeOutcome {
            db_revoked_count: 0,
            db_supported: false,
            notified: false,
        };
    };
    let normalized_target = match target_session_id.map(normalize_uuid).transpose() {
        Ok(value) => value,
        Err(_) => {
            return AuthSessionRevokeOutcome {
                db_revoked_count: 0,
                db_supported: false,
                notified: false,
            };
        }
    };
    if normalized_target.is_none() && !revoke_others {
        return AuthSessionRevokeOutcome {
            db_revoked_count: 0,
            db_supported: false,
            notified: false,
        };
    }

    let Ok(mut tx) = session_dao::begin_request(
        writer,
        session_dao::Isolation::Fresh,
        REQUEST_TIMEOUT_MS,
        claims,
        SELF_PROFILE_PATH,
    )
    .await
    else {
        return AuthSessionRevokeOutcome {
            db_revoked_count: 0,
            db_supported: false,
            notified: false,
        };
    };

    let (sql, args) = statement(&auth_sessions_delete_query(
        &session.session_id,
        normalized_target.as_deref(),
        revoke_others,
    ));
    let deleted_ids: Vec<String> =
        match sqlx::query_scalar_with(sql, args).fetch_all(&mut *tx).await {
            Ok(ids) => ids,
            Err(_) => {
                return AuthSessionRevokeOutcome {
                    db_revoked_count: 0,
                    db_supported: false,
                    notified: false,
                };
            }
        };

    let actor = session.actor.to_string();
    let payload = match normalized_target.as_deref() {
        Some(sid) => format!("session:{actor}:{sid}"),
        None => format!("invalidate:{actor}"),
    };
    let notified = crate::storage::emit_pg_notify(&mut tx, AUTH_REVOKE_CHANNEL, &payload)
        .await
        .is_ok();
    if tx.commit().await.is_err() {
        return AuthSessionRevokeOutcome {
            db_revoked_count: 0,
            db_supported: false,
            notified: false,
        };
    }

    AuthSessionRevokeOutcome {
        db_revoked_count: u64::try_from(deleted_ids.len()).unwrap_or(0),
        db_supported: true,
        notified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB_ID: &str = "11111111-1111-4111-8111-111111111111";
    const DEL_ID: &str = "22222222-2222-4222-8222-222222222222";
    const SESS_ID: &str = "33333333-3333-4333-8333-333333333333";

    #[test]
    fn dlq_queries_bind_identifiers_and_target_expected_relations() {
        let (hooks_sql, _) = statement(&hooks_query(Some(SUB_ID), Some(DEL_ID)));
        assert!(hooks_sql.0.contains(r#""private"."integration_hooks""#));
        assert!(hooks_sql.0.contains(r#""id" >"#));
        assert!(!hooks_sql.0.contains(SUB_ID));
        assert!(!hooks_sql.0.contains(DEL_ID));

        let (dlq_sql, _) = statement(&dlq_list_query(&[SUB_ID.to_owned()], 250));
        assert!(dlq_sql.0.contains(r#""private"."integration_deliveries""#));
        assert!(dlq_sql.0.contains("ANY("));
        assert!(dlq_sql.0.contains("LIMIT"));
        assert!(!dlq_sql.0.contains(SUB_ID));

        let (replay_sql, _) = statement(&dlq_replay_update_query(&[DEL_ID.to_owned()]));
        assert!(
            replay_sql
                .0
                .contains(r#""private"."integration_dlq_deliveries""#)
        );
        assert!(replay_sql.0.contains("lease_token"));
        assert!(replay_sql.0.contains("NULL"));
        assert!(replay_sql.0.contains("now()"));
        assert!(replay_sql.0.contains("RETURNING"));
        assert!(!replay_sql.0.contains(DEL_ID));
    }

    #[test]
    fn self_scoped_queries_always_filter_by_auth_uid() {
        let (prof_sql, _) = statement(&profile_query());
        assert!(prof_sql.0.contains(r#""public"."profiles""#));
        assert!(prof_sql.0.contains("auth.uid()"));

        let (roles_sql, _) = statement(&roles_query());
        assert!(roles_sql.0.contains(r#""public"."user_roles""#));
        assert!(roles_sql.0.contains("auth.uid()"));

        let (notif_sql, _) = statement(&notifications_query());
        assert!(notif_sql.0.contains(r#""public"."notifications""#));
        assert!(notif_sql.0.contains("auth.uid()"));

        let (audit_sql, _) = statement(&gdpr_deletion_audit_query(
            DEL_ID,
            r#"{"status":"pending_review"}"#.into(),
        ));
        assert!(audit_sql.0.contains(r#""public"."audit_events""#));
        assert!(audit_sql.0.contains("auth.uid()"));
        assert!(!audit_sql.0.contains(DEL_ID));

        let (sess_list_sql, _) = statement(&auth_sessions_list_query());
        assert!(sess_list_sql.0.contains(r#""auth"."sessions""#));
        assert!(sess_list_sql.0.contains("auth.uid()"));

        let (sess_del_sql, _) = statement(&auth_sessions_delete_query(SESS_ID, None, true));
        assert!(sess_del_sql.0.contains(r#""auth"."sessions""#));
        assert!(sess_del_sql.0.contains("auth.uid()"));
        assert!(!sess_del_sql.0.contains(SESS_ID));
    }

    #[test]
    fn normalize_delivery_ids_caps_and_deduplicates() {
        let upper = DEL_ID.to_ascii_uppercase();
        let out = normalize_delivery_ids(&[upper, DEL_ID.to_owned()]);
        assert_eq!(out, Ok(vec![DEL_ID.to_owned()]));

        let too_many: Vec<String> = (0..=MAX_DLQ_REPLAY_IDS)
            .map(|_| DEL_ID.to_owned())
            .collect();
        assert_eq!(
            normalize_delivery_ids(&too_many),
            Err(ComplianceDaoError::BadRequest)
        );
        assert_eq!(
            normalize_delivery_ids(&["not-a-uuid".to_owned()]),
            Err(ComplianceDaoError::BadRequest)
        );
    }

    #[test]
    fn dlq_write_error_maps_permission_and_missing_relation_safely() {
        let err = sqlx::Error::Protocol("ungranted".into());
        assert_eq!(
            map_dlq_write_error(&err),
            ComplianceDaoError::DlqReplayUnavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("40001")),
            ComplianceDaoError::Unavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("55P03")),
            ComplianceDaoError::Unavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("08006")),
            ComplianceDaoError::Unavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("42501")),
            ComplianceDaoError::DlqReplayUnavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("42P01")),
            ComplianceDaoError::DlqReplayUnavailable
        );
        assert_eq!(
            map_dlq_sqlstate(Some("42703")),
            ComplianceDaoError::DlqReplayUnavailable
        );
    }
}
