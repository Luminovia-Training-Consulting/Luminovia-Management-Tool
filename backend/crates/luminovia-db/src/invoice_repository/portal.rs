//! Sign-in challenges and the three fixed bootstrap reads. The public
//! capability check cannot dispatch a session-bound request.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, period::stamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod wire_read_dao;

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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PortalEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PortalAccessInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Access {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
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
    let row = super::access::sign_in(db, id).await?.ok_or(DENIED)?;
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
    let actor = wire_read_dao::identity(db).await?;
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
    let permissions = wire_read_dao::permissions(db).await?;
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
#[derive(Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InstallationCapabilities"))]
pub(crate) struct InstallationCapabilities {
    installation_id: String,
    edition: String,
    licence_status: &'static str,
    customer_ready: bool,
    lms_available: bool,
    marketplace_available: bool,
    company_premium_switch_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    academy_standard_only: Option<bool>,
}
impl Installation {
    async fn load(db: &mut PgConnection) -> Result<Self> {
        let r = crate::invoice_repository::projection_dao::portal_installation()
            .row_optional(db)
            .await?
            .ok_or(DENIED)?;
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
    fn public_fields(&self) -> InstallationCapabilities {
        let internal = self.internal();
        let lms = internal && self.enabled;
        InstallationCapabilities {
            installation_id: self.id.clone(),
            edition: self.edition.clone(),
            licence_status: self.status,
            customer_ready: false,
            lms_available: lms,
            marketplace_available: internal,
            company_premium_switch_available: lms,
            academy_standard_only: (self.matching_release && self.standard).then_some(true),
        }
    }
}
async fn capabilities(db: &mut PgConnection, _: Empty) -> Result<Value> {
    serde_json::to_value(Installation::load(db).await?.public_fields()).map_err(|_| INVALID)
}
impl InvoiceRepository {
    /// Restricted health and boot probe. The service login has only one
    /// database role. Use empty claims and a constant path, with no route,
    /// SQL, account or query parameters supplied by the anonymous caller.
    async fn public_installation(&self) -> Result<Installation> {
        let mut tx = super::session_dao::public_read(
            &self.reader,
            CAPABILITIES,
            super::session_dao::Method::Post,
        )
        .await?;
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
