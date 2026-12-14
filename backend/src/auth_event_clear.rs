//! A clear also consumes undelivered auth events visible under the same
//! journal lock. No identifier or payload is returned to the caller.
pub const CONSUME: &str = "with consumed as (insert into private.auth_clear_receipts(id) select id from private.auth_clear_pending) select exists(select from private.auth_clear_gate)";
