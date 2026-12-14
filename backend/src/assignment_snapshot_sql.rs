//! Validating every session and snapshotting just the job's sessions are
//! deliberately distinct. Never expose full meeting credentials to a SELECT.
pub(crate) const CHECK: &str = "select mode,venue_type,platform,meeting_url,company_platform
 from private.assignment_session_checks limit 50001";
pub(crate) const SAVE: &str = "insert into private.assignment_snapshot_write(claim_id,sessions)
 select claim_id,sessions from private.assignment_snapshot_payload";
