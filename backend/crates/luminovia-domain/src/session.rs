//! Authenticated session assurance level and trusted actor context.

use crate::identifiers::UserId;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Assurance {
    Aal1,
    Aal2,
}

/// Only the trusted session adapter and isolated comparison fixture construct this.
pub struct InvoiceSession {
    pub actor: UserId,
    pub session_id: String,
    pub assurance: Assurance,
}
