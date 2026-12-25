//! Staged adapter for confirmed review operations only. Not an HTTP route.
//! No DB transaction survives a storage request. The coordinator renews the
//! original caller's authority before each phase. Leases are never timed out.
use super::*;
use luminovia_domain::deletion_worker::{
    DeletionError, DeletionObject, DeletionResult, DeletionServices, DeletionStatus, DeletionWork,
    ScopedPermit, ServiceFuture, execute_deletion,
};
use sqlx::{PgPool, Postgres, Transaction};
pub(super) mod account;
mod apply;
mod apply_dao;
mod auth;
pub(super) mod cleanup;
mod dao;
mod dependents;
mod scope_dao;
pub use auth::configure;
mod assignment;
mod manifest;
mod markers {
    //! Confirmation may change only these two fields before execution. Work on
    //! copies of already readable rows. Never reconstruct restricted projections.
    use super::super::snapshot::digest;
    use super::*;
    use crate::invoice_repository::canonical::canonical;

    fn row(raw: &str) -> Result<Value> {
        let value = serde_json::from_str(raw).map_err(|_| INVALID)?;
        // Digests bind the exact original JSONB bytes. Fail closed if a future
        // field (for example a scaled decimal) cannot be reproduced losslessly.
        if canonical(&value) != raw {
            return Err(CHANGED);
        }
        Ok(value)
    }

    pub(super) fn original_profile(raw: &str) -> Result<String> {
        let mut value = row(raw)?;
        let active = value.get_mut("active").ok_or(CHANGED)?;
        if active.as_bool() != Some(false) {
            return Err(CHANGED);
        }
        *active = Value::Bool(true);
        Ok(digest(canonical(&value).as_bytes()))
    }

    pub(super) fn original_document(raw: &str) -> Result<String> {
        let mut value = row(raw)?;
        let stamp = value.get_mut("deleted_at").ok_or(CHANGED)?;
        match stamp {
            Value::Null => Ok(digest(raw.as_bytes())),
            Value::String(_) => {
                *stamp = Value::Null;
                Ok(digest(canonical(&value).as_bytes()))
            }
            _ => Err(CHANGED),
        }
    }
}
mod policy_dao;
pub use policy_dao::{check_identity, require_account_storage};
mod preflight {
    use super::*;
    use std::sync::OnceLock;
    struct Approval {
        login: String,
        policy: String,
        templates_only: bool,
    }
    static APPROVED: OnceLock<Approval> = OnceLock::new();
    pub fn templates_only() -> bool {
        APPROVED
            .get()
            .is_some_and(|approval| approval.templates_only)
    }
    /// Both sides of the authenticated IPC channel must explicitly agree on scope.
    pub fn configured_templates_only() -> Result<bool> {
        match std::env::var_os("LUMINOVIA_REMOVAL_SCOPE") {
            None => Ok(false),
            Some(scope) if scope == "course_template" => Ok(true),
            _ => Err(DENIED),
        }
    }
    pub fn configured_accounts_enabled() -> Result<bool> {
        match std::env::var_os("LUMINOVIA_REMOVAL_ACCOUNT_ENABLED").as_deref() {
            None => Ok(false),
            Some(v) if v == "0" => Ok(false),
            Some(v) if v == "1" => Ok(true),
            Some(_) => Err(DENIED),
        }
    }
    pub fn approve(login: &str, hash: &str) -> Result<()> {
        let templates_only = configured_templates_only()?;
        if !fence::valid(login)
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(DENIED);
        }
        APPROVED
            .set(Approval {
                login: login.to_owned(),
                policy: hash.to_owned(),
                templates_only,
            })
            .map_err(|_| DENIED)
    }
    pub(super) fn enabled() -> Result<()> {
        APPROVED.get().map(|_| ()).ok_or(ReadError::Unavailable)
    }
    pub async fn verify(db: &mut PgConnection) -> Result<()> {
        let mut tx = super::policy_dao::begin_check(db).await?;
        check_policy(&mut tx).await?;
        tx.rollback().await?;
        Ok(())
    }
    async fn check_policy(db: &mut PgConnection) -> Result<()> {
        let approval = APPROVED.get().ok_or(ReadError::Unavailable)?;
        use sha2::{Digest, Sha256};
        let hooks = policy_dao::hooks(db, &approval.login).await?;
        if hooks.len() != 3 {
            return Err(DENIED);
        }
        for (stamp, definition) in hooks {
            let expected = format!(
                "native-cleanup-v1:{}:{}",
                approval.login,
                luminovia_domain::hex::encode_lower(&Sha256::digest(definition.as_bytes()))
            );
            if stamp.as_deref() != Some(expected.as_str()) {
                return Err(DENIED);
            }
        }
        if fence::fingerprint(db, &approval.login).await? != approval.policy {
            return Err(DENIED);
        }
        Ok(())
    }
    pub(super) async fn check(db: &mut PgConnection, session: &InvoiceSession) -> Result<()> {
        check_policy(db).await?;
        let actor = session.actor.to_string();
        let claims = json!({"sub":actor,"role":"authenticated","aal":session.assurance,"session_id":session.session_id});
        crate::invoice_repository::session_dao::request(
            &mut *db,
            claims.to_string(),
            "/rpc/deletion_execution",
        )
        .await?;
        confirm::lock_actor(db).await?;
        policy_dao::actor(db, &actor).await
    }
    pub(super) async fn permit(db: &mut PgConnection, p: &Permit<'_>) -> Result<()> {
        policy_dao::permit(db, p.permit(), p.operation_id()).await
    }
}
pub(super) mod storage;

mod assignment_dao;
pub mod fence;
pub use preflight::{
    approve, configured_accounts_enabled, configured_templates_only, templates_only, verify,
};
pub use storage::{ObjectStorage, verify_storage};

/// Execution is opt-in per kind even when the preview registry grows. Accounts
/// require the separately configured Auth bridge. Payments are voided, never removed.
pub fn supports(kind: &str) -> bool {
    root(kind).is_ok()
}

/// The HTTP adapter and the isolated worker share a closed list of reads.
/// No path or database role can be selected by the HTTP caller.
pub fn account_read_path(name: &str) -> Option<&'static str> {
    Some(match name {
        "account_me" => "/rest/v1/rpc/account_me",
        "deletion_access" => "/rest/v1/rpc/deletion_access",
        "deletion_resources" => "/rest/v1/rpc/deletion_resources",
        "deletion_operations" => "/rest/v1/rpc/deletion_operations",
        _ => return None,
    })
}

fn ipc_envelope(
    templates_only: bool,
    accounts: bool,
    token: &str,
    args: &Value,
) -> std::result::Result<Value, u16> {
    if templates_only && accounts {
        return Err(503);
    }
    Ok(if templates_only {
        serde_json::json!({"token":token,"args":args,"templates_only":true})
    } else if accounts {
        serde_json::json!({"token":token,"args":args,"accounts":true})
    } else {
        serde_json::json!({"token":token,"args":args})
    })
}

/// Submit one of the fixed account-removal operations to the isolated removal
/// coordinator. The caller session remains the bearer authority; the HMAC key
/// authenticates only this Unix IPC request.
#[cfg(target_os = "linux")]
pub async fn account_operation(
    templates_only: bool,
    accounts: bool,
    key: &zeroize::Zeroizing<String>,
    token: &str,
    name: &'static str,
    args: &Value,
) -> std::result::Result<Value, u16> {
    use crate::worker_ipc::{Client, Error, Family};
    use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};
    use tokio::time::Instant;
    const MAX_TOKEN_BYTES: usize = 16 * 1024;

    if (account_read_path(name).is_none()
        && !matches!(
            name,
            "deletion_preview" | "deletion_confirm" | "deletion_execution"
        ))
        || !args.is_object()
        || token.len() > MAX_TOKEN_BYTES
        || !valid_user_token(token)
        || [
            "SUPABASE_ANON_KEY",
            "SUPABASE_SERVICE_ROLE_KEY",
            "SERVICE_ROLE_KEY",
            "LUMINOVIA_FINANCE_PUBLISHABLE_KEY",
        ]
        .iter()
        .any(|name| std::env::var(name).is_ok_and(|credential| credential == token))
    {
        return Err(401);
    }

    let dir = Path::new("/run/luminovia-edge/removal");
    let metadata = tokio::fs::symlink_metadata(dir).await.map_err(|_| 503u16)?;
    if !metadata.is_dir() || metadata.mode() & 0o027 != 0 {
        return Err(503);
    }
    let path = dir.join("removal.sock");
    let client = Client::new(key, &path, metadata.uid(), Family::Removal).map_err(|_| 503u16)?;
    // Keep the full-account wire format for existing deployments. Older workers
    // reject the template marker, so a mixed-version pair cannot widen scope.
    let envelope = ipc_envelope(templates_only, accounts, token, args)?;
    let started = Instant::now();
    let wait = Duration::from_secs(12);
    match client
        .call(name, &envelope, started, started + wait, wait, Ok)
        .await
    {
        Ok(value) => Ok(value),
        Err(Error::Declined(status)) => Err(status),
        Err(_) => Err(503),
    }
}

#[cfg(target_os = "linux")]
fn valid_user_token(token: &str) -> bool {
    let mut parts = token.split('.');
    let [Some(header), Some(payload), Some(signature)] = [parts.next(), parts.next(), parts.next()]
    else {
        return false;
    };
    parts.next().is_none()
        && [header, payload, signature].iter().all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

fn root(kind: &str) -> Result<&'static str> {
    scoped_root(kind, templates_only())
}

#[test]
fn template_worker_refuses_other_registered_targets() {
    assert!(scoped_root("course_template", true).is_ok());
    for kind in ["document", "account", "course_run", "organisation", "job"] {
        assert!(scoped_root(kind, true).is_err());
    }
    assert!(scoped_root("course_run", false).is_ok());
}

#[test]
fn ipc_envelope_matches_scope_combinations() {
    let args = json!({"p_kind": "course_run"});
    assert_eq!(
        ipc_envelope(true, false, "a.b.c", &args),
        Ok(json!({"token": "a.b.c", "args": args, "templates_only": true}))
    );
    assert_eq!(
        ipc_envelope(false, true, "a.b.c", &args),
        Ok(json!({"token": "a.b.c", "args": args, "accounts": true}))
    );
    assert_eq!(
        ipc_envelope(false, false, "a.b.c", &args),
        Ok(json!({"token": "a.b.c", "args": args}))
    );
    assert_eq!(ipc_envelope(true, true, "a.b.c", &args), Err(503));
}

fn scoped_root(kind: &str, restricted: bool) -> Result<&'static str> {
    // Both confirmation and resumption resolve the stored kind here. An
    // opaque plan or operation from an earlier deployment cannot widen scope.
    if restricted && kind != "course_template" {
        return Err(DENIED);
    }
    match kind {
        "account" if auth::ready() => review_root(kind),
        "course_run"
        | "job"
        | "assignment"
        | "organisation"
        | "organisation_contact"
        | "course_template"
        | "personal_event"
        | "availability"
        | "global_event"
        | "topic"
        | "announcement"
        | "course_session"
        | "wiki_page"
        | "forum_thread"
        | "forum_post"
        | "chat_room"
        | "message"
        | "resource_comment"
        | "course_review"
        | "contract"
        | "invoice"
        | "building_block"
        | "saved_job_view"
        | "document" => review_root(kind),
        _ => Err(DENIED),
    }
}

type Tx = Transaction<'static, Postgres>;
type Permit<'a> = ScopedPermit<'a, InvoiceSession, String>;
struct Worker<'a> {
    repository: &'a InvoiceRepository,
    pool: &'a PgPool,
    storage: &'a ObjectStorage,
}
struct Operation {
    result: DeletionResult,
    objects: Vec<DeletionObject>,
    applied: bool,
    plan: String,
    expected: Option<Value>,
}
struct Verified {
    tx: Tx,
    operation: Operation,
    scope: Option<Scope>,
    catalog: Catalog,
    uploads: u64,
}

fn error(e: ReadError) -> DeletionError {
    match e {
        ReadError::Denied => DeletionError::Unauthorized,
        ReadError::Conflict => DeletionError::Dependency,
        _ => DeletionError::Unavailable,
    }
}
/// Invoke only from a trusted accounts coordinator after confirmation commits.
/// The coordinator must retain a pending receipt on any provider failure.
pub async fn resume(
    repository: &InvoiceRepository,
    pool: &PgPool,
    storage: &ObjectStorage,
    session: &InvoiceSession,
    operation_id: &str,
) -> Result<DeletionResult> {
    let id = uuid(operation_id)?;
    let worker = Worker {
        repository,
        pool,
        storage,
    };
    execute_deletion(session, &id, &worker)
        .await
        .map_err(|e| match e {
            DeletionError::Unauthorized => DENIED,
            DeletionError::Dependency => CHANGED,
            DeletionError::Unavailable => ReadError::Unavailable,
        })
}
impl Worker<'_> {
    async fn start(&self, session: &InvoiceSession) -> Result<Tx> {
        preflight::enabled()?;
        // Normal account, MFA, installation and session validation remain mandatory.
        let auth = self
            .repository
            .transaction(session, false, "/rpc/deletion_execution", false)
            .await?;
        auth.commit().await?;
        let mut tx = policy_dao::begin_worker(self.pool).await?;
        preflight::check(&mut tx, session).await?;
        Ok(tx)
    }
    async fn issue(&self, session: &InvoiceSession, id: &str) -> Result<String> {
        let mut tx = self.start(session).await?;
        let operation = manifest::operation(&mut tx, id, None).await?;
        let permit = dao::issue(&mut tx, id).await?;
        tx.commit().await?;
        if operation.result.kind == "account" && !operation.applied {
            account::precheck().await?;
        }
        Ok(permit)
    }
    async fn verified(&self, p: &Permit<'_>) -> Result<Verified> {
        let mut tx = self.start(p.caller()).await?;
        let mut operation =
            manifest::operation(&mut tx, p.operation_id(), Some(p.permit())).await?;
        let catalog = Catalog::load(&mut tx).await?;
        let mut scope = None;
        let mut uploads = 0;
        if operation.result.status != DeletionStatus::Completed {
            if !operation.applied {
                let id = &operation.result.id;
                let kind = &operation.result.kind;
                let a = authority::authorize(&mut tx, kind, id)
                    .await?
                    .ok_or(DENIED)?;
                let before = Scope::build(&mut tx, &catalog, &a, kind, id).await?;
                confirm::lock_graph(&mut tx, &catalog, &before).await?;
                if catalog != Catalog::load(&mut tx).await? {
                    return Err(CHANGED);
                }
                operation =
                    manifest::operation(&mut tx, p.operation_id(), Some(p.permit())).await?;
                let id = &operation.result.id;
                let kind = &operation.result.kind;
                let a = authority::authorize(&mut tx, kind, id)
                    .await?
                    .ok_or(DENIED)?;
                let current = Scope::build(&mut tx, &catalog, &a, kind, id).await?;
                if before.0 != current.0 || operation.applied {
                    return Err(CHANGED);
                }
                uploads = manifest::uploads(&mut tx, &current).await?;
                if uploads == 0 {
                    manifest::snapshot(&mut tx, &operation, &catalog, &current, &a).await?;
                    dao::access(&mut tx, &operation, &catalog, &current).await?;
                    apply::check_before_release(&mut tx, &catalog, &current, &operation).await?;
                }
                scope = Some(current);
            } else {
                manifest::target_absent(&mut tx, &operation).await?;
            }
            manifest::objects(&mut tx, &operation, scope.as_ref()).await?;
        }
        preflight::permit(&mut tx, p).await?;
        Ok(Verified {
            tx,
            operation,
            scope,
            catalog,
            uploads,
        })
    }
    async fn object(&self, p: &Permit<'_>, item: &DeletionObject) -> Result<()> {
        let mut state = self.verified(p).await?;
        if state.uploads > 0 || !state.operation.objects.contains(item) {
            return Err(CHANGED);
        }
        let applied = state.operation.applied;
        crate::invoice_repository::insert_dao::native_removal_storage_permits(
            &mut state.tx,
            p.permit(),
            &item.bucket,
            &item.path,
        )
        .await?;
        state.tx.commit().await?;
        // A committed DB phase must never delete a reappearing key on retry.
        if applied {
            if !self.storage.absent(p, item).await? {
                return Err(CHANGED);
            }
            return Ok(());
        }
        self.storage.remove(p, item).await
    }
    async fn finish(&self, p: &Permit<'_>) -> Result<DeletionResult> {
        let mut state = self.verified(p).await?;
        let op = &state.operation;
        if op.result.status == DeletionStatus::Completed {
            return Ok(op.result.clone());
        }
        if !op.applied || state.uploads != 0 {
            return Err(CHANGED);
        }
        let db = &mut *state.tx;
        manifest::target_absent(db, op).await?;
        manifest::storage_absent(db, op).await?;
        if op.result.kind == "account" {
            account::check_auth_references(db, &op.result.id).await?;
            if !auth::absent(db, &op.result.id).await? {
                return Err(CHANGED);
            }
        }
        cleanup::complete(db, op, p).await?;
        let id = p.operation_id();
        crate::invoice_repository::mutation_dao::delete_removal_permits(&mut *db, id, p.permit())
            .await?;
        receipt_dao::record(
            db,
            receipt_dao::Phase::Completed,
            &op.result.id,
            json!({"operation_id":id,"kind":op.result.kind}).to_string(),
        )
        .await?;
        state.tx.commit().await?;
        Ok(DeletionResult {
            status: DeletionStatus::Completed,
            ..state.operation.result
        })
    }
}
impl DeletionServices for Worker<'_> {
    type CallerCapability = InvoiceSession;
    type Permit = String;
    fn authorize<'a>(
        &'a self,
        caller: &'a InvoiceSession,
        id: &'a str,
    ) -> ServiceFuture<'a, String> {
        Box::pin(async move { self.issue(caller, id).await.map_err(error) })
    }
    fn work<'a>(&'a self, p: &'a Permit<'a>) -> ServiceFuture<'a, DeletionWork> {
        Box::pin(async move {
            let state = self.verified(p).await.map_err(error)?;
            state
                .tx
                .commit()
                .await
                .map_err(|_| DeletionError::Unavailable)?;
            let result = state.operation.result;
            let auth_user_id = (result.kind == "account"
                && result.status != DeletionStatus::Completed)
                .then(|| result.id.clone());
            Ok(DeletionWork {
                operation_id: result.operation_id,
                status: result.status,
                kind: result.kind,
                auth_user_id,
                id: result.id,
                objects: state.operation.objects,
                pending_uploads: state.uploads,
            })
        })
    }
    fn remove_object<'a>(
        &'a self,
        p: &'a Permit<'a>,
        object: &'a DeletionObject,
    ) -> ServiceFuture<'a, ()> {
        Box::pin(async move { self.object(p, object).await.map_err(error) })
    }
    fn object_absent<'a>(
        &'a self,
        p: &'a Permit<'a>,
        object: &'a DeletionObject,
    ) -> ServiceFuture<'a, bool> {
        Box::pin(async move { self.storage.absent(p, object).await.map_err(error) })
    }
    fn apply<'a>(&'a self, p: &'a Permit<'a>) -> ServiceFuture<'a, ()> {
        Box::pin(async move {
            let state = self.verified(p).await.map_err(error)?;
            apply::run(state, p).await.map_err(error)
        })
    }
    fn delete_auth_user<'a>(&'a self, p: &'a Permit<'a>, user: &'a str) -> ServiceFuture<'a, ()> {
        Box::pin(async move {
            let state = self.verified(p).await.map_err(error)?;
            auth::invoke(state, p, user, true)
                .await
                .map(|_| ())
                .map_err(error)
        })
    }
    fn auth_user_absent<'a>(&'a self, p: &'a Permit<'a>, user: &'a str) -> ServiceFuture<'a, bool> {
        Box::pin(async move {
            let state = self.verified(p).await.map_err(error)?;
            auth::invoke(state, p, user, false).await.map_err(error)
        })
    }
    fn complete<'a>(&'a self, p: &'a Permit<'a>) -> ServiceFuture<'a, DeletionResult> {
        Box::pin(async move { self.finish(p).await.map_err(error) })
    }
}
