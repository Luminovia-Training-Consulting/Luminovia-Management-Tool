//! Redacted platform system, storage, queue, and release overview for admins/owners.
mod dao;
use super::{
    DENIED, Empty, PgConnection, Result, Row, Value, at, flag, instant, json, optional, text,
};
use sqlx::postgres::PgRow;
use std::collections::BTreeMap;

fn count(r: &PgRow, key: &str) -> Result<i64> {
    Ok(r.try_get(key)?)
}

fn optional_at(r: &PgRow, key: &str) -> Result<Option<String>> {
    optional(r, key)?.as_deref().map(instant).transpose()
}

pub(super) async fn overview(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let installation = dao::installation(&mut *db).await?.ok_or(DENIED)?;
    let storage_rows = dao::storage(&mut *db).await?;
    let versions = dao::storage_versions(&mut *db).await?.ok_or(DENIED)?;
    let entities = dao::entities(&mut *db).await?.ok_or(DENIED)?;

    let mut total_documents = 0_i64;
    let mut total_bytes = 0_i64;
    let mut active_documents = 0_i64;
    let mut archived_documents = 0_i64;
    let mut clean_documents = 0_i64;
    let mut pending_documents = 0_i64;
    let mut kinds = BTreeMap::<String, (i64, i64)>::new();
    let mut statuses = BTreeMap::<String, (i64, i64)>::new();

    for row in storage_rows {
        let kind = text(&row, "kind")?;
        let status = text(&row, "status")?;
        let archived = flag(&row, "archived")?;
        let doc_count = count(&row, "document_count")?;
        let bytes = count(&row, "total_bytes")?;
        total_documents = total_documents.saturating_add(doc_count);
        total_bytes = total_bytes.saturating_add(bytes);
        if archived {
            archived_documents = archived_documents.saturating_add(doc_count);
        } else {
            active_documents = active_documents.saturating_add(doc_count);
        }
        if status == "clean" {
            clean_documents = clean_documents.saturating_add(doc_count);
        } else if matches!(status.as_str(), "quarantined" | "scanning") {
            pending_documents = pending_documents.saturating_add(doc_count);
        }
        let kind_entry = kinds.entry(kind).or_default();
        kind_entry.0 = kind_entry.0.saturating_add(doc_count);
        kind_entry.1 = kind_entry.1.saturating_add(bytes);
        let status_entry = statuses.entry(status).or_default();
        status_entry.0 = status_entry.0.saturating_add(doc_count);
        status_entry.1 = status_entry.1.saturating_add(bytes);
    }

    let mut by_kind: Vec<(String, i64, i64)> = kinds
        .into_iter()
        .map(|(k, (docs, bytes))| (k, docs, bytes))
        .collect();
    by_kind.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    let mut by_status: Vec<(String, i64, i64)> = statuses
        .into_iter()
        .map(|(s, (docs, bytes))| (s, docs, bytes))
        .collect();
    by_status.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Ok(json!({
        "installation": {
            "edition": text(&installation, "edition")?,
            "installed_release": optional(&installation, "installed_release")?,
            "licensed_release": optional(&installation, "licensed_release")?,
            "lms_enabled": flag(&installation, "lms_enabled")?,
            "server_time": at(&installation, "server_time")?,
        },
        "storage": {
            "total_documents": total_documents,
            "total_bytes": total_bytes,
            "active_documents": active_documents,
            "archived_documents": archived_documents,
            "clean_documents": clean_documents,
            "pending_documents": pending_documents,
            "version_count": count(&versions, "version_count")?,
            "version_bytes": count(&versions, "total_bytes")?,
            "by_kind": by_kind.into_iter().map(|(kind, document_count, total_bytes)| {
                json!({
                    "kind": kind,
                    "document_count": document_count,
                    "total_bytes": total_bytes,
                })
            }).collect::<Vec<_>>(),
            "by_status": by_status.into_iter().map(|(status, document_count, total_bytes)| {
                json!({
                    "status": status,
                    "document_count": document_count,
                    "total_bytes": total_bytes,
                })
            }).collect::<Vec<_>>(),
        },
        "entities": {
            "profiles": count(&entities, "profiles")?,
            "lecturers": count(&entities, "lecturers")?,
            "organisations": count(&entities, "organisations")?,
            "course_templates": count(&entities, "course_templates")?,
            "course_runs": count(&entities, "course_runs")?,
            "jobs_published": count(&entities, "jobs_published")?,
            "jobs_filled": count(&entities, "jobs_filled")?,
            "support_tickets_open": count(&entities, "support_tickets_open")?,
        },
        "mail_queue": {
            "pending": count(&entities, "mail_outbox_pending")?,
            "failed": count(&entities, "mail_outbox_failed")?,
        },
        "audit": {
            "events_total": count(&entities, "audit_events_total")?,
            "latest_event_at": optional_at(&entities, "latest_audit_at")?,
        },
        "runtime_guidance": {
            "health_live_path": "/health/live",
            "health_ready_path": "/health/ready",
            "updater_unit": "luminovia-update.service",
            "backup_mode": "scheduled_postgresql_and_storage",
        },
    }))
}
