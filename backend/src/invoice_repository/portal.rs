//! Sign-in challenges and the three fixed bootstrap reads. The public
//! capability check cannot dispatch a session-bound request.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, period::stamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const ACCESS: &str = "/rpc/portal_access";
const GRANTS: &str = "/rpc/get_my_permissions";
const CAPABILITIES: &str = "/rpc/installation_capabilities";

super::api_routes::api_routes! {
 PORTAL_ROUTES,PortalAccessRequest,portal;
 Access(Access),"portal_access",false,access;
 Grants(Empty),"get_my_permissions",false,permissions;
 Installation(Empty),"installation_capabilities",false,capabilities;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    #[serde(default)]
    p_include_actor: bool,
}

pub(super) fn bootstrap(path: &str) -> bool {
    matches!(path, ACCESS | GRANTS | CAPABILITIES)
}

// Return true only if this method fully authorized a fixed bootstrap
// read. Otherwise the ordinary per-operation account and licence gates
// must still run in the same transaction.
pub(super) async fn authorize(
    db: &mut PgConnection,
    id: &str,
    path: &str,
    all: bool,
) -> Result<bool> {
    let row=sqlx::query("select password_pending,privileged,admitted,operational,participant,guest
 from private.portal_sign_in where current_user='authenticated' and id=$1::text::uuid and id=auth.uid()
 and row_security_active('public.invoices'::regclass)
 and row_security_active('public.payment_records'::regclass)")
.bind(id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if row.try_get::<bool, _>("password_pending")? {
        return Err(ReadError::PasswordSetup);
    }
    // reader_identity applies the singleton policy and live session-bound
    // TOTP verification. Once password setup is excluded, an active owner
    // or admin missing from this view still needs the authenticator.
    let admitted = row.try_get::<bool, _>("admitted")?;
    if !admitted && row.try_get::<bool, _>("privileged")? {
        return Err(ReadError::AuthenticatorRequired);
    }
    if !bootstrap(path) {
        return Ok(false);
    }
    if all {
        return Err(DENIED);
    }
    let install = Installation::load(db).await?;
    // Dedicated installations expose status even before the operator selects
    // a course release. Access to the course area needs an exact release match.
    if !install.internal() && path == CAPABILITIES {
        return Ok(true);
    }
    if !admitted {
        return Err(DENIED);
    }
    let actor = row;
    let learning =
        actor.try_get::<bool, _>("operational")? || actor.try_get::<bool, _>("participant")?;
    let allowed = if install.internal() {
        learning || (path != CAPABILITIES && actor.try_get::<bool, _>("guest")?)
    } else {
        path == ACCESS
            && learning
            && install.matching_release
            && matches!(install.status, "active" | "grace")
    };
    if !allowed {
        return Err(DENIED);
    }
    Ok(true)
}

async fn access(db: &mut PgConnection, input: Access) -> Result<Value> {
    let actor: Option<(String, bool, bool, bool)> = sqlx::query_as(
        "select id::text,operational,participant,guest from private.reader_identity where id=auth.uid()",
    )
    .fetch_optional(db)
    .await?;
    let admitted = actor
        .as_ref()
        .is_some_and(|(_, operational, participant, guest)| *operational || *participant || *guest);
    if input.p_include_actor {
        return Ok(if admitted {
            json!(actor.map(|(id, ..)| id))
        } else {
            Value::Null
        });
    }
    Ok(Value::Bool(admitted))
}
async fn permissions(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let permissions = sqlx::query_scalar::<_, String>(
        "select distinct permission::text from private.reader_grants order by 1",
    )
    .fetch_all(db)
    .await?;
    Ok(json!(permissions))
}

struct Installation {
    id: String,
    edition: String,
    status: &'static str,
    enabled: bool,
    matching_release: bool,
    standard: bool,
}
pub(super) fn licence_period(r: &sqlx::postgres::PgRow) -> Result<&'static str> {
    let observed = jiff::Timestamp::now();
    Ok(if observed < stamp(r.try_get("starts_at")?)? {
        "scheduled"
    } else if observed < stamp(r.try_get("expires_at")?)? {
        "active"
    } else if observed < stamp(r.try_get("grace_until")?)? {
        "grace"
    } else {
        "expired"
    })
}
impl Installation {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        let r=sqlx::query("select installation_id::text,edition::text,enabled,licensed,starts_at::text,expires_at::text,
 grace_until::text,matching_release,standard_modules from private.portal_installation")
.fetch_optional(db).await?.ok_or(DENIED)?;
        let edition: String = r.try_get("edition")?;
        let status = if edition == "internal" {
            "not-required"
        } else if !r.try_get::<bool, _>("licensed")? {
            "unlicensed"
        } else {
            licence_period(&r)?
        };
        Ok(Self {
            id: r.try_get("installation_id")?,
            edition,
            status,
            enabled: r.try_get("enabled")?,
            matching_release: r
                .try_get::<Option<bool>, _>("matching_release")?
                .unwrap_or(false),
            standard: r
                .try_get::<Option<bool>, _>("standard_modules")?
                .unwrap_or(false),
        })
    }
    fn internal(&self) -> bool {
        self.edition == "internal"
    }
    fn public_fields(&self) -> Value {
        let internal = self.internal();
        let lms = internal && self.enabled;
        let mut output = json!({"installation_id":self.id,"edition":self.edition,"licence_status":self.status,
 "customer_ready":false,"lms_available":lms,"marketplace_available":internal,
 "company_premium_switch_available":lms});
        if self.matching_release && self.standard {
            output["academy_standard_only"] = Value::Bool(true);
        }
        output
    }
}
async fn capabilities(db: &mut PgConnection, _: Empty) -> Result<Value> {
    Ok(Installation::load(db).await?.public_fields())
}
impl InvoiceRepository {
    /// Restricted health and boot probe. The service login has only one
    /// database role. Use empty claims and a constant path, with no route,
    /// SQL, account or query parameters supplied by the anonymous caller.
    async fn public_installation(&self) -> Result<Installation> {
        let mut tx = self.reader.begin().await?;
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local datestyle = 'ISO, YMD'")
            .execute(&mut *tx)
            .await?;
        crate::invoice_repository::session_dao::request(
            &mut *tx,
            r#"{"role":"anon"}"#,
            CAPABILITIES,
        )
        .await?;
        sqlx::query("select 1 where auth.uid() is null and current_user='authenticated'")
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(DENIED)?;
        let output = Installation::load(&mut tx).await?;
        tx.commit().await?;
        Ok(output)
    }
    pub async fn public_installation_capabilities(&self) -> Result<Vec<u8>> {
        serde_json::to_vec(&self.public_installation().await?.public_fields()).map_err(|_| INVALID)
    }
    pub async fn is_internal_installation(&self) -> Result<bool> {
        Ok(self.public_installation().await?.internal())
    }
}
