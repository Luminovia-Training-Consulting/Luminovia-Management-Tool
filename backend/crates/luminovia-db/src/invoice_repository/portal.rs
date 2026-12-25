//! Sign-in challenges and the fixed bootstrap reads. The public
//! capability check cannot dispatch a session-bound request.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, period::stamp, records::instant,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

mod wire_read_dao;

type Result<T> = std::result::Result<T, ReadError>;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const ACCESS: &str = "/rpc/portal_access";
const GRANTS: &str = "/rpc/get_my_permissions";
const CAPABILITIES: &str = "/rpc/installation_capabilities";
const BOOTSTRAP: &str = "/rpc/portal_bootstrap";
const DEFAULT_WIDGETS: [&str; 5] = [
    "teaching_day",
    "activity",
    "contracts",
    "files",
    "followups",
];

super::api_routes::api_routes! {
 PORTAL_ROUTES,PortalAccessRequest,portal;
 Access(Access),"portal_access",false,access;
 Grants(Empty),"get_my_permissions",false,permissions;
 Installation(Empty),"installation_capabilities",false,capabilities;
 Bootstrap(Empty),"portal_bootstrap",false,bootstrap_payload;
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

#[derive(Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PortalBootstrapPreferences"))]
pub(crate) struct BootstrapPreferences {
    widget_order: Vec<String>,
    hidden_widgets: Vec<String>,
    version: i32,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PortalBootstrapAvatar"))]
pub(crate) struct BootstrapAvatar {
    version_id: String,
    updated_at: String,
}

#[derive(Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PortalBootstrapResponse"))]
pub(crate) struct PortalBootstrapResponse {
    access: bool,
    permissions: Vec<String>,
    capabilities: InstallationCapabilities,
    directory: Option<Vec<String>>,
    preferences: Option<BootstrapPreferences>,
    avatar: Option<BootstrapAvatar>,
}

pub(super) fn bootstrap(path: &str) -> bool {
    matches!(path, ACCESS | GRANTS | CAPABILITIES | BOOTSTRAP)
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
    let operational = actor.try_get::<bool, _>("operational")?;
    let participant = actor.try_get::<bool, _>("participant")?;
    let guest = actor.try_get::<bool, _>("guest")?;
    let allowed = bootstrap_allowed(
        install.internal(),
        path,
        operational,
        participant,
        guest,
        install.matching_release,
        install.status,
    );
    if !allowed {
        return Err(DENIED);
    }
    Ok(true)
}

fn bootstrap_allowed(
    internal: bool,
    path: &str,
    operational: bool,
    participant: bool,
    guest: bool,
    matching_release: bool,
    status: &str,
) -> bool {
    let learning = operational || participant;
    if internal {
        learning || guest
    } else {
        matches!(path, ACCESS | BOOTSTRAP)
            && learning
            && matching_release
            && matches!(status, "active" | "grace")
    }
}

fn optional_bootstrap_reads(
    internal: bool,
    status: &str,
    operational: bool,
    participant: bool,
    guest: bool,
) -> (bool, bool, bool) {
    let allow_directory = operational || participant || guest;
    let allow_account_reads = operational && (internal || status == "active");
    (allow_directory, allow_account_reads, allow_account_reads)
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
fn is_pg_denied(err: &ReadError) -> bool {
    matches!(err, ReadError::Denied)
}

async fn optional_roles(db: &mut PgConnection, user_id: &str) -> Result<Option<Vec<String>>> {
    let mut savepoint = db.begin().await?;
    let outcome = crate::invoice_repository::projection_dao::directory_roles_for_user_id(user_id)
        .scalar_all::<String>(&mut savepoint)
        .await;
    match outcome {
        Ok(roles) => {
            savepoint.commit().await?;
            Ok(Some(roles))
        }
        Err(err) => {
            savepoint.rollback().await?;
            let mapped = ReadError::from(err);
            if is_pg_denied(&mapped) {
                Ok(None)
            } else {
                Err(mapped)
            }
        }
    }
}

async fn optional_preferences(db: &mut PgConnection) -> Result<Option<BootstrapPreferences>> {
    let mut savepoint = db.begin().await?;
    let outcome: Result<Option<BootstrapPreferences>> = async {
        let Some(r) = crate::invoice_repository::projection_dao::account_dashboard()
            .row_optional(&mut savepoint)
            .await?
        else {
            return Ok(Some(BootstrapPreferences {
                widget_order: DEFAULT_WIDGETS.into_iter().map(str::to_owned).collect(),
                hidden_widgets: Vec::new(),
                version: 0,
            }));
        };
        Ok(Some(BootstrapPreferences {
            widget_order: r.try_get::<Vec<String>, _>("widget_order")?,
            hidden_widgets: r.try_get::<Vec<String>, _>("hidden_widgets")?,
            version: r.try_get::<i32, _>("version")?,
        }))
    }
    .await;
    match outcome {
        Ok(prefs) => {
            savepoint.commit().await?;
            Ok(prefs)
        }
        Err(err) if is_pg_denied(&err) => {
            savepoint.rollback().await?;
            Ok(None)
        }
        Err(err) => {
            savepoint.rollback().await?;
            Err(err)
        }
    }
}

async fn optional_avatar(db: &mut PgConnection, user_id: &str) -> Result<Option<BootstrapAvatar>> {
    let mut savepoint = db.begin().await?;
    let outcome: Result<Option<BootstrapAvatar>> = async {
        let Some((Some(version_id), raw_updated_at, mime_type, size_bytes)) =
            wire_read_dao::account_picture(&mut savepoint, user_id).await?
        else {
            return Ok(None);
        };
        let is_png = mime_type == "image/png" && (1..=2_097_152).contains(&size_bytes);
        if !is_png {
            return Ok(None);
        }
        let updated_at = instant(&raw_updated_at)?;
        Ok(Some(BootstrapAvatar {
            version_id,
            updated_at,
        }))
    }
    .await;
    match outcome {
        Ok(avatar) => {
            savepoint.commit().await?;
            Ok(avatar)
        }
        Err(err) if is_pg_denied(&err) => {
            savepoint.rollback().await?;
            Ok(None)
        }
        Err(err) => {
            savepoint.rollback().await?;
            Err(err)
        }
    }
}

async fn bootstrap_payload(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let actor = wire_read_dao::identity(db).await?;
    let (user_id, operational, participant, guest) = match actor {
        Some((id, operational, participant, guest)) => (Some(id), operational, participant, guest),
        None => (None, false, false, false),
    };
    let admitted = operational || participant || guest;
    let permissions = wire_read_dao::permissions(db).await?;
    let install = Installation::load(db).await?;
    let (allow_directory, allow_preferences, allow_avatar) = optional_bootstrap_reads(
        install.internal(),
        install.status,
        operational,
        participant,
        guest,
    );
    let directory = match (allow_directory, user_id.as_deref()) {
        (true, Some(uid)) => optional_roles(db, &uid.to_ascii_lowercase()).await?,
        _ => None,
    };
    let preferences = if allow_preferences {
        optional_preferences(db).await?
    } else {
        None
    };
    let avatar = match (allow_avatar, user_id.as_deref()) {
        (true, Some(uid)) => optional_avatar(db, &uid.to_ascii_lowercase()).await?,
        _ => None,
    };
    let payload = PortalBootstrapResponse {
        access: admitted,
        permissions,
        capabilities: install.public_fields(),
        directory,
        preferences,
        avatar,
    };
    serde_json::to_value(payload).map_err(|_| INVALID)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_can_bootstrap_capabilities_on_internal_installation() {
        for path in [CAPABILITIES, ACCESS, GRANTS, BOOTSTRAP] {
            assert!(
                bootstrap_allowed(true, path, false, false, true, false, "not-required"),
                "internal {path}"
            );
            assert!(
                !bootstrap_allowed(true, path, false, false, false, false, "not-required"),
                "internal no-role {path}"
            );
        }
        for path in [ACCESS, GRANTS, BOOTSTRAP] {
            assert!(
                !bootstrap_allowed(false, path, false, false, true, true, "active"),
                "dedicated guest denied {path}"
            );
        }
        for path in [ACCESS, BOOTSTRAP] {
            assert!(bootstrap_allowed(
                false, path, true, false, false, true, "active"
            ));
            assert!(bootstrap_allowed(
                false, path, false, true, false, true, "grace"
            ));
            assert!(!bootstrap_allowed(
                false, path, true, false, false, false, "active"
            ));
            assert!(!bootstrap_allowed(
                false, path, true, false, false, true, "expired"
            ));
        }
    }

    #[test]
    fn optional_bootstrap_reads_respect_role_and_licence_state() {
        assert_eq!(
            optional_bootstrap_reads(true, "not-required", false, false, true),
            (true, false, false)
        );
        assert_eq!(
            optional_bootstrap_reads(true, "not-required", false, true, false),
            (true, false, false)
        );
        assert_eq!(
            optional_bootstrap_reads(true, "not-required", true, false, false),
            (true, true, true)
        );
        assert_eq!(
            optional_bootstrap_reads(false, "active", true, false, false),
            (true, true, true)
        );
        assert_eq!(
            optional_bootstrap_reads(false, "grace", true, false, false),
            (true, false, false)
        );
        assert_eq!(
            optional_bootstrap_reads(false, "active", false, false, false),
            (false, false, false)
        );
    }
}
