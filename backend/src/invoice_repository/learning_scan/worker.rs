//! Dedicated files worker only. Each call uses a fresh transaction. Commit
//! only a successful call and roll back every error. Keep the lease through
//! storage cleanup. Supply identities from verified worker/session metadata
//! and the SHA-256 of the immutable bytes processed by the scanner.
use super::{BAD, DENIED, ReadError, Result, id, policy::Scope, select};
use crate::invoice_repository::file_worker::{Verdict, digest};
use sqlx::{PgConnection, Postgres, Row, Transaction};
pub struct Scan<'a> {
    pub installation: &'a str,
    pub actor: &'a str,
    pub document_id: &'a str,
    pub version_id: &'a str,
    pub action: Action<'a>,
}
#[derive(Clone, Copy)]
pub enum Action<'a> {
    Begin {
        sha256: &'a str,
    },
    Clean {
        lease: &'a str,
        sha256: &'a str,
        scanner_version: &'a str,
    },
    Rejected {
        lease: &'a str,
        sha256: &'a str,
        scanner_version: &'a str,
    },
    ScanError {
        lease: &'a str,
    },
    End {
        lease: &'a str,
    },
}
pub async fn academy_course_material_scan(
    tx: &mut Transaction<'_, Postgres>,
    s: Scan<'_>,
) -> Result<String> {
    run(tx, s, Scope::Academy).await
}
pub async fn course_submission_scan(
    tx: &mut Transaction<'_, Postgres>,
    s: Scan<'_>,
) -> Result<String> {
    run(tx, s, Scope::Submission).await
}
pub async fn learning_upload_scan(
    tx: &mut Transaction<'_, Postgres>,
    s: Scan<'_>,
) -> Result<String> {
    run(tx, s, Scope::Learning).await
}
async fn lock(db: &mut PgConnection, scope: Scope) -> Result<()> {
    // Match the respective reservation's actor/course lock order.
    // Sequential statements retain lock ordering and independent snapshots.
    // Returning only a constant avoids transferring private row contents.
    const PERSON: &str = "
        select 1 from private.learning_worker_identity for share;
        select 1 from private.learning_worker_profile for share;
        select 1 from private.learning_worker_roles order by role for share;";
    const COURSE: &str = "
        select 1 from private.learning_worker_course for no key update;
        select 1 from private.learning_worker_company for share;
        select 1 from private.learning_worker_premium for share;";
    const INSTALLATION: &str = "
        select 1 from private.learning_worker_installation for share;
        select 1 from private.learning_worker_platform for share;";
    const TARGET: &str = "
        select 1 from private.learning_worker_client for share;
        select 1 from private.learning_worker_participant for share;
        select 1 from private.learning_worker_enrolment for share;
        select 1 from private.learning_worker_room for share;
        select 1 from private.learning_worker_member for share;
        select 1 from private.learning_worker_session for share;
        select 1 from private.learning_worker_portfolio for share;
        select 1 from private.learning_worker_h5p for share;
        select 1 from private.learning_worker_scorm for share;
        select 1 from private.learning_worker_submission for share;
        select 1 from private.learning_worker_academy for share;";
    let (first, second) = if scope == Scope::Academy {
        (PERSON, COURSE)
    } else {
        (COURSE, PERSON)
    };
    for group in [INSTALLATION, first, second, TARGET] {
        sqlx::Executor::execute(&mut *db, group).await?;
    }
    Ok(())
}
async fn run(tx: &mut Transaction<'_, Postgres>, s: Scan<'_>, scope: Scope) -> Result<String> {
    let db = &mut **tx;
    sqlx::query("select 1 where current_user='service_role' and current_setting('role',true)='service_role'").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let (state, lease, hash, scanner) = match s.action {
        Action::Begin { sha256 } => ("scanning", None, Some(sha256), None),
        Action::End { lease } => ("end", Some(lease), None, None),
        Action::ScanError { lease } => ("scan_error", Some(lease), None, None),
        Action::Clean {
            lease,
            sha256,
            scanner_version,
        } => ("clean", Some(lease), Some(sha256), Some(scanner_version)),
        Action::Rejected {
            lease,
            sha256,
            scanner_version,
        } => ("rejected", Some(lease), Some(sha256), Some(scanner_version)),
    };
    if hash.is_some_and(|value| !digest(value)) {
        return Err(BAD);
    }
    let actor = id(s.actor)?;
    let doc = id(s.document_id)?;
    let version = id(s.version_id)?;
    let lease = lease.map(id).transpose()?;
    select(db, &doc, &version).await?;
    sqlx::query("select set_config('luminovia.scan_installation',$1,true),set_config('luminovia.scan_actor',$2,true),
 set_config('luminovia.scan_scope',$3,true),set_config('luminovia.scan_lease',$4,true),set_config('luminovia.scan_state',$5,true),
 set_config('luminovia.scan_hash',$6,true),set_config('luminovia.scan_scanner',$7,true)")
 .bind(id(s.installation)?).bind(&actor).bind(scope.name()).bind(lease.as_deref().unwrap_or("")).bind(state).bind(hash.unwrap_or("")).bind(scanner.unwrap_or("")).execute(&mut *db).await?;
    if state == "end" {
        return sqlx::query_scalar("delete from private.learning_worker_lease returning id::text")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED);
    }
    if lease.is_none() {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('permanent-deletion',0))")
            .execute(&mut *db)
            .await?;
    }
    lock(db, scope).await?;
    if scope == Scope::Submission {
        super::submission::admit(db).await?;
    }
    let r = sqlx::query(
        "select edition,expected_sha256,kind,purpose,manager,teacher,client,
                   mixed,verified,learner,premium from private.learning_worker_authorized",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    scope.admit(&r)?;
    let expected: &str = r.try_get("expected_sha256")?;
    if hash.is_some_and(|value| value != expected) {
        return Err(DENIED);
    }
    let edition = r.try_get::<&str, _>("edition")?;
    let action = scanner
        .map(|value| {
            let verdict = match state {
                "clean" => Verdict::Clean,
                "rejected" if scope == Scope::Learning => Verdict::Rejected,
                "rejected" => Verdict::ExtendedRejection,
                _ => return Err(DENIED),
            };
            verdict.audit(value, edition).ok_or(DENIED)
        })
        .transpose()?;
    let lease = if let Some(token) = lease {
        sqlx::query("select id from private.learning_worker_lease for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        token
    } else {
        sqlx::query("select id from private.learning_worker_document for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if sqlx::query("select id from private.learning_worker_lease")
            .fetch_optional(&mut *db)
            .await?
            .is_some()
        {
            return Err(ReadError::Conflict);
        }
        let token:String=sqlx::query_scalar("insert into private.learning_worker_lease(document_id,version_id) values($1::text::uuid,$2::text::uuid) returning id::text").bind(&doc).bind(&version).fetch_one(&mut *db).await?;
        sqlx::query("select set_config('luminovia.scan_lease',$1,true)")
            .bind(&token)
            .execute(&mut *db)
            .await?;
        token
    };
    let current: String =
        sqlx::query_scalar("select status from private.learning_worker_document for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let (previous, stored, receipt): (String, Option<String>, Option<String>) = sqlx::query_as(
        "select status,sha256,scanner_version from private.learning_worker_version for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if scope == Scope::Learning
        && current == state
        && previous == state
        && state != "scanning"
        && stored.as_deref() == hash
        && (if state == "clean" {
            receipt.is_some()
        } else {
            receipt.as_deref() == scanner
        })
    {
        return Ok(lease);
    }
    for old in [current.as_str(), previous.as_str()] {
        if !(old == "scanning"
            || state == "scanning" && matches!(old, "quarantined" | "scan_error"))
        {
            return Err(DENIED);
        }
    }
    // Read protection only after authorization, lease acquisition and both
    // row locks. Exact retries above have no pending mutation to protect.
    let (retained, linked): (bool, bool) =
        sqlx::query_as("select retained,linked from private.learning_worker_version_guards")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if retained {
        return Err(ReadError::Conflict);
    }
    let next_hash = hash.filter(|_| scanner.is_some());
    if linked
        && (previous != state || stored.as_deref() != next_hash || receipt.as_deref() != scanner)
    {
        return Err(BAD);
    }
    let ver = sqlx::query(crate::admin_activity::LEARNING)
        .bind(state)
        .bind(next_hash)
        .bind(scanner)
        .bind(previous)
        .execute(&mut *db)
        .await?;
    if ver.rows_affected() != 1 {
        return Err(DENIED);
    }
    let result =
        sqlx::query("update private.learning_worker_document set status=$1 where status=$2")
            .bind(state)
            .bind(current)
            .execute(&mut *db)
            .await?;
    if result.rows_affected() != 1 {
        return Err(DENIED);
    }
    if let Some(action) = action {
        sqlx::query(crate::admin_activity::LEARNING_SCAN)
            .bind(actor)
            .bind(action)
            .bind(doc)
            .execute(db)
            .await?;
    }
    Ok(lease)
}

pub const LEARNING_WORKER_ROUTES: &[&str] = &[
    "/rest/v1/rpc/academy_course_material_scan",
    "/rest/v1/rpc/course_submission_scan",
    "/rest/v1/rpc/learning_upload_scan",
];

/// Only the verified service gateway calls this adapter. Refuse actor or
/// installation overrides in the request, including duplicate fields.
pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    path: &str,
    body: crate::invoice_repository::file_worker::FileInput<'_>,
) -> Result<serde_json::Value> {
    use serde::Deserialize;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Payload {
        p_document_id: String,
        p_version_id: String,
        p_action: String,
        // These keys are always present in the Edge call, including nulls.
        #[serde(deserialize_with = "serde::Deserialize::deserialize")]
        p_lease_id: Option<String>,
        #[serde(deserialize_with = "serde::Deserialize::deserialize")]
        p_sha256: Option<String>,
        #[serde(deserialize_with = "serde::Deserialize::deserialize")]
        p_scanner_version: Option<String>,
    }
    let scope = match path {
        "/rest/v1/rpc/academy_course_material_scan" => Scope::Academy,
        "/rest/v1/rpc/course_submission_scan" => Scope::Submission,
        "/rest/v1/rpc/learning_upload_scan" => Scope::Learning,
        _ => return Err(DENIED),
    };
    let p: Payload = body.object().ok_or(BAD)?;
    let action = match (
        p.p_action.as_str(),
        p.p_lease_id.as_deref(),
        p.p_sha256.as_deref(),
        p.p_scanner_version.as_deref(),
    ) {
        ("begin", None, Some(sha256), None) => Action::Begin { sha256 },
        ("clean", Some(lease), Some(sha256), Some(scanner_version)) => Action::Clean {
            lease,
            sha256,
            scanner_version,
        },
        ("rejected", Some(lease), Some(sha256), Some(scanner_version)) => Action::Rejected {
            lease,
            sha256,
            scanner_version,
        },
        ("scan_error", Some(lease), None, None) => Action::ScanError { lease },
        ("end", Some(lease), None, None) => Action::End { lease },
        _ => return Err(BAD),
    };
    let actor = verified_uploader(tx, installation, &p.p_document_id, &p.p_version_id).await?;
    let token = run(
        tx,
        Scan {
            installation,
            actor: &actor,
            document_id: &p.p_document_id,
            version_id: &p.p_version_id,
            action,
        },
        scope,
    )
    .await?;
    Ok(serde_json::Value::String(token))
}

pub(crate) async fn verified_uploader(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    document: &str,
    version: &str,
) -> Result<String> {
    let db = &mut **tx;
    select(db, document, version).await?;
    sqlx::query("select set_config('luminovia.scan_installation',$1,true)")
        .bind(id(installation)?)
        .execute(&mut *db)
        .await?;
    sqlx::query_scalar("select actor::text from private.scan_worker_uploader")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
