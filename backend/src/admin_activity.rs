//! Atomic statements shared by the Rust DAOs and the offline privilege installer.
//! Only the original mutation can supply a journal row. The result of each
//! command is derived from that mutation, even when its action is filtered.
//! The installer matches the exact compiled SQL, including the entire CTE.
pub fn audits() -> impl Iterator<Item = (&'static str, &'static str)> {
    use crate::invoice_repository::journal_dao;
    journal_dao::producer_signatures().chain(journal_dao::signatures())
}
include!("admin_worker_activity.rs");

// Grants can be replayed. RETURNING a constant needs no extra SELECT grant
// and produces no event for a conflicting insert or a repeated revocation.
pub const ISSUE: &str = "with issued as (
 insert into private.academy_support_mutate_issue
 (id,installation_id,grantee_id,grantee_email,granted_by,scope,course_id,purpose,duration_minutes,granted_at,expires_at)
 values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::uuid,$6,$7::text::uuid,$8,$9,$10::text::timestamptz,$11::text::timestamptz)
 on conflict do nothing returning 1)
 insert into private.journal_support(actor_id,action,resource_id)
 select auth.uid(),'academy.support.granted',$1::text::uuid from issued on conflict do nothing";
pub const REVOKE: &str = "with revoked as (
 update private.academy_support_mutate_revoke set revoked_at=$1::text::timestamptz,revoked_by=auth.uid()
 where revoked_at is null returning id,revoked_by)
 insert into private.journal_support(actor_id,action,resource_id)
 select revoked_by,'academy.support.revoked',id from revoked on conflict do nothing";

// A submission has no portal actor. The existing duplicate lookup bypasses
// this insert, and the worker still gets the generated enquiry identifier.
pub const ENQUIRY: &str = "with received as (
 insert into private.entry_worker_enquiry(sender_hash,submission_id,payload)
 values($1,$2::text::uuid,$3::text::jsonb) returning id),
 receipt as (insert into private.journal_enquiry(action,resource_id)
 select 'enquiry.received',id from received on conflict do nothing)
 select id::text from received";

// Each scanner already locks its version and document. Join the pre-update
// status and document identity against the versions actually updated. Return
// one row per change so SQLx keeps the stale-state checks on all verdicts.
macro_rules! complete {
    ($statement:literal) => {
        concat!(
            "with scanned as (",
            $statement,
            " returning id,status,sha256,scanner_version),
 receipt as (insert into private.journal_upload(actor_id,action,resource_id)
 select v.uploaded_by,'document.uploaded',v.document_id
 from scanned s join private.journal_upload_origin v using(id)
 where s.status='clean' and s.sha256 ~ '^[0-9a-f]{64}$' and s.scanner_version is not null
 on conflict do nothing)
 select 1 from scanned"
        )
    };
}
pub const FILE: &str =
    complete!("update private.file_worker_scan_version set status=$1,sha256=$2,scanner_version=$3");
pub const LEARNING: &str = complete!(
    "update private.learning_worker_version set status=$1,sha256=$2,scanner_version=$3 where status=$4"
);
pub const BILLING: &str = complete!(
    "update private.billing_worker_version set status='clean',sha256=$1,scanner_version=$2
 where id=$3::text::uuid and document_id=$4::text::uuid and status='scanning'"
);
