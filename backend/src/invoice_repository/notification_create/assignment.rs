//! Use the source command's validated snapshots. The outbox needs a state
//! label, never a second grant to read private proposal or invoice documents.
use serde_json::Value;
#[derive(Clone, Copy)]
pub(in crate::invoice_repository) enum Assignment {
    Submitted,
    Applied,
    Rejected,
    Rescheduled,
    Cancelled,
}
impl Assignment {
    pub(in crate::invoice_repository) fn approved(original: &Value, proposal: &Value) -> Self {
        if proposal.get("cancel").and_then(Value::as_bool) == Some(true) {
            Self::Cancelled
        } else if proposal.get("retire_session_id").is_some()
            || original.get("sessions") != proposal.get("sessions")
        {
            Self::Rescheduled
        } else {
            Self::Applied
        }
    }
    /// Company edits contain changed fields only, already normalized by
    /// the proposal command and matched to the original source fingerprint.
    pub(in crate::invoice_repository) fn patch(snapshot: &Value, patch: &Value) -> Self {
        if patch.get("sessions").is_some()
            || patch.get("retire_session_id").is_some()
            || patch.get("cancel").and_then(Value::as_bool) == Some(true)
        {
            Self::approved(snapshot, patch)
        } else {
            Self::Applied
        }
    }
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Submitted => "submitted",
            Self::Applied => "applied",
            Self::Rejected => "rejected",
            Self::Rescheduled => "rescheduled",
            Self::Cancelled => "cancelled",
        }
    }
}
