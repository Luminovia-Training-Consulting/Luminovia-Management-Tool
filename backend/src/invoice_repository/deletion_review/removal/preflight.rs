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
            crate::hex::encode_lower(&Sha256::digest(definition.as_bytes()))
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
