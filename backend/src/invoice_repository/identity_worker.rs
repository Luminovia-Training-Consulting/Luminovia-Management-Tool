//! Internal accounts service only. One method per fresh SERIALIZABLE
//! transaction. Never expose this adapter to HTTP or deserialize an actor.
//! Installation comes from worker configuration and identity outcomes from
//! the trusted provider. Roll back on any error, commit before external I/O.
use super::{ReadError, parse_uuid_bytes};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
mod academy;
mod execute;
mod internal;
mod invitation_input;
mod invitation_rejection;
mod mail_test_input;
mod password;
mod placement;
mod provision;
mod reserve;
mod roles_input;
pub use academy::{academy_reject_invitation_delivery, finish_academy_account};
pub use execute::{IDENTITY_WORKER_ROUTES, execute};
pub use internal::{
    claim_company_participant_invitation, complete_account_creation, complete_account_invitation,
    complete_account_invitation as complete_invitation, complete_invitation_delivery_failure,
    finish_company_participant_invitation,
};
pub(super) use invitation_input::lecturer as lecturer_input;
pub use invitation_input::{
    account_creation_input, account_creation_input_value, normalize_invitation,
    normalize_invitation_value,
};
pub use invitation_rejection::{definite_rejection, invitation_rejection};
pub use mail_test_input::{MailCheck, mail_test_input};
pub use reserve::reserve_academy_company_invitation;
pub use roles_input::role_command;

/// Fixed accounts invitation operations through the authenticated identity
/// socket. Account HTTP requests cannot choose a worker family or socket path.
#[cfg(target_os = "linux")]
pub async fn accounts_invitation_operation(
    key: &zeroize::Zeroizing<String>,
    name: &'static str,
    args: &Value,
) -> std::result::Result<Value, u16> {
    use crate::worker_ipc::{Client, Family};
    use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};
    use tokio::time::Instant;
    const ERROR: u16 = 503;
    let op = match name {
        "complete_account_creation"
        | "claim_company_participant_invitation"
        | "finish_company_participant_invitation"
        | "reserve_academy_company_invitation"
        | "finish_academy_account"
        | "academy_reject_invitation_delivery"
        | "complete_invitation_delivery_failure" => name,
        "complete_invitation" | "complete_account_invitation" => "complete_invitation",
        _ => return Err(ERROR),
    };
    let dir = Path::new("/run/luminovia-edge/identity");
    let meta = std::fs::symlink_metadata(dir).map_err(|_| ERROR)?;
    if !meta.is_dir() || meta.mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let path = dir.join("identity.sock");
    let client = Client::new(key, &path, meta.uid(), Family::Identity).map_err(|_| ERROR)?;
    let start = Instant::now();
    let wait = Duration::from_secs(12);
    client
        .call(op, args, start, start + wait, wait, Ok)
        .await
        .map_err(|err| match err {
            crate::worker_ipc::Error::Declined(status) => status,
            _ => ERROR,
        })
}
type Tx<'a> = Transaction<'a, Postgres>;
type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const CONFLICT: ReadError = ReadError::Conflict;
const INVALID: ReadError = ReadError::Invalid;
fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

async fn begin(db: &mut PgConnection, installation: &str, op: &str, key: &str) -> Result<String> {
    let key = uuid(key)?;
    sqlx::query("select set_config('TimeZone','UTC',true),set_config('DateStyle','ISO, YMD',true),
 set_config('luminovia.identity_installation',$1,true),set_config('luminovia.identity_op',$2,true),
 set_config('luminovia.identity_request',$3,true),set_config('luminovia.identity_invite',$4,true),
 set_config('luminovia.identity_actor','',true),set_config('luminovia.identity_user','',true),
 set_config('luminovia.identity_mail','',true),set_config('luminovia.identity_org','',true),set_config('luminovia.identity_course','',true)")
 .bind(uuid(installation)?).bind(op).bind(&key).bind(if op=="invitation"{key.as_str()}else{""}).execute(&mut *db).await?;
    sqlx::query("select installation_id from private.identity_pin for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if matches!(op, "academy" | "reserve") {
        super::academy::seat_revision::SeatWriter::Identity
            .advance(db)
            .await?;
    } else if matches!(op, "creation" | "invitation") {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('portal-user-activation',0))")
            .execute(db)
            .await?;
    }
    Ok(key)
}
async fn context(
    db: &mut PgConnection,
    actor: &str,
    user: Option<&str>,
    org: Option<&str>,
    email: &str,
    course: Option<&str>,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.identity_actor',$1,true),set_config('luminovia.identity_user',$2,true),
 set_config('luminovia.identity_org',$3,true),set_config('luminovia.identity_mail',$4,true),set_config('luminovia.identity_course',$5,true)")
 .bind(uuid(actor)?).bind(user.map(uuid).transpose()?.unwrap_or_default()).bind(org.unwrap_or_default()).bind(email).bind(course.unwrap_or_default()).execute(db).await?;
    Ok(())
}
async fn company(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.identity_org for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn platform(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select enabled from private.identity_platform where enabled for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    company(db).await
}
async fn class(db: &mut PgConnection, id: Option<&str>) -> Result<()> {
    if let Some(id) = id {
        sqlx::query("select id from private.identity_class where id=$1::text::uuid for key share")
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}

struct Authority {
    roles: Vec<String>,
    permissions: Vec<(String, String)>,
}
impl Authority {
    async fn lock(db: &mut PgConnection, actor: &str) -> Result<Self> {
        sqlx::query(
            "select id from private.identity_profile where id=$1::text::uuid and active for share",
        )
        .bind(actor)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        let roles=sqlx::query_scalar("select role::text from private.identity_roles where user_id=$1::text::uuid order by role for share").bind(actor).fetch_all(&mut *db).await?;
        let permissions =
            sqlx::query_as("select role::text,permission::text from private.identity_authority")
                .fetch_all(db)
                .await?;
        Ok(Self { roles, permissions })
    }
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|(_, p)| p == permission)
    }
    async fn client(&self, db: &mut PgConnection, actor: &str) -> Result<bool> {
        Ok(self.roles.iter().any(|r|r=="client") && sqlx::query("select user_id from private.identity_client where user_id=$1::text::uuid and removed_at is null for share").bind(actor).fetch_optional(db).await?.is_some())
    }
}
async fn assign(
    db: &mut PgConnection,
    user: &str,
    name: &str,
    role: &str,
    org: Option<&str>,
) -> Result<()> {
    if sqlx::query("update private.identity_profile set display_name=$2 where id=$1::text::uuid")
        .bind(user)
        .bind(name)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(DENIED);
    }
    // Updating display_name above locks the reserved profile before the grant.
    if role == "admin" {
        super::role_admission::administrator(db, user, super::role_admission::Channel::Identity)
            .await?;
    }
    password::before_grant(db, user).await?;
    sqlx::query("insert into private.identity_assign(user_id,role) values($1::text::uuid,$2) on conflict do nothing").bind(user).bind(role).execute(&mut *db).await?;
    if role == "client"
        && let Some(org) = org
    {
        company(db).await?;
        if sqlx::query(
            "update private.identity_client set removed_at=null where user_id=$1::text::uuid",
        )
        .bind(user)
        .execute(&mut *db)
        .await?
        .rows_affected()
            == 0
        {
            sqlx::query("insert into private.identity_client(user_id,organisation_id) values($1::text::uuid,$2::text::uuid)").bind(user).bind(org).execute(db).await?;
        }
    }
    Ok(())
}
async fn audit(
    db: &mut PgConnection,
    actor: &str,
    event: &str,
    resource: &str,
    details: Value,
) -> Result<()> {
    sqlx::query(crate::admin_activity::IDENTITY)
        .bind(actor)
        .bind(event)
        .bind(resource)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn roles(db: &mut PgConnection, user: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("select role::text from private.identity_roles where user_id=$1::text::uuid order by role for share").bind(user).fetch_all(db).await?)
}

/// Completion is intentionally narrower than the private identity worker.
/// No user-supplied path, worker family or RPC name is forwarded.
#[cfg(target_os = "linux")]
pub async fn finish_lecturer_invitation(
    key: &zeroize::Zeroizing<String>,
    delivered: bool,
    args: &serde_json::Value,
) -> std::result::Result<(), &'static str> {
    let op = if delivered {
        "complete_invitation"
    } else {
        "complete_invitation_delivery_failure"
    };
    let data = accounts_invitation_operation(key, op, args)
        .await
        .map_err(|_| "unavailable invitation completion")?;
    data.is_null()
        .then_some(())
        .ok_or("invalid invitation completion")
}
