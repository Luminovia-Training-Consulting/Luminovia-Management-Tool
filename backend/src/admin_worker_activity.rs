// These statements only journal rows returned by their own INSERT. The
// caller cannot supply created_at. Rust applies the 30-day window on read
// and purge (oversight::audit), including records from older producers.
// The dedicated workers have independent logins. The same signed source
// grants apply even if the browser command projections are absent. Preserve
// the count of accepted source writes, including suppressed journal actions.
macro_rules! worker_receipt {
    ($source:literal, $values:literal, $journal:literal, $filter:literal) => {
        concat!(
            "with recorded as (insert into ",
            $source,
            "(actor_id,action,resource_id,details) ",
            $values,
            " returning id,actor_id,action,resource_id,created_at),
 receipt as (insert into ",
            $journal,
            "(id,actor_id,action,resource_id,created_at)
 select id,actor_id,action,resource_id,created_at from recorded
 where ",
            $filter,
            " on conflict do nothing) select 1 from recorded"
        )
    };
}

pub const IDENTITY: &str = worker_receipt!(
    "private.identity_journal_source",
    "values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    "private.identity_journal_event",
    "action in ('account.created','invitation.sent','invitation.failed','academy.account.created','company.participant_placement_saved')"
);
pub const INTEGRATION: &str = worker_receipt!(
    "private.ciw_journal_source",
    "values($1::text::uuid,'course.enrolment.changed',$2::text::uuid,$3::text::jsonb)",
    "private.ciw_journal_event",
    "action='course.enrolment.changed'"
);
pub const ASSIGNMENT: &str = worker_receipt!(
    "private.removal_assignment_journal_source",
    "values(auth.uid(),'assignment.deletion.applied',$1::text::uuid,$2::text::jsonb)",
    "private.removal_journal_event",
    "action='assignment.deletion.applied'"
);
pub const PUBLICATION: &str = worker_receipt!(
    "portal_publication.journal_source",
    "values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
    "portal_publication.journal_event",
    "action='job.lifecycle.published'"
);

// The reviewer and removal executor already have SELECT plus column-restricted
// INSERT on audit_events. Keep those direct write paths. Retain just the
// enumerated resource kind, never an operation ID or the full deletion JSON.
macro_rules! deletion_receipt {
    ($event:literal, $journal:literal) => {
        concat!(
            "with recorded as (insert into public.audit_events(actor_id,action,resource_id,details)
 values(auth.uid(),'",
            $event,
            "',$1::text::uuid,$2::text::jsonb)
 returning id,actor_id,action,resource_id,created_at,details->>'kind' as kind),
 receipt as (insert into private.",
            $journal,
            "(id,actor_id,action,resource_id,created_at,resource_kind)
 select id,actor_id,action,resource_id,created_at,kind from recorded
 where kind in
 ('account','job','assignment','organisation','organisation_contact','course_template',
 'course_run','course_session','topic','building_block','announcement','global_event')
 on conflict do nothing) select 1 from recorded"
        )
    };
}
pub const CONFIRMED: &str =
    deletion_receipt!("resource.deletion.confirmed", "deletion_journal_event");
pub const COMPLETED: &str =
    deletion_receipt!("resource.deletion.completed", "removal_journal_event");

// These restricted actions belong only in the underlying audit log. The
// upload receipt is owned by the version transition, never a scan verdict.
pub const HANDOFF: &str = "insert into public.audit_events(actor_id,action,resource_id,details) values(auth.uid(),'organisation.contact.reassigned',$1::text::uuid,$2::text::jsonb)";
pub const STAGED: &str = "insert into private.lw_audit(actor_id,action,resource_id,details) select actor,'course.lti_dynamic_registration_staged',run_id,$1::text::jsonb from private.lw_manager";
pub const FILE_SCAN: &str = "insert into private.file_worker_scan_audit(actor_id,action,resource_id) values($1::text::uuid,$2,$3::text::uuid)";
pub const LEARNING_SCAN: &str = "insert into private.learning_worker_audit(actor_id,action,resource_id) values($1::text::uuid,$2,$3::text::uuid)";
pub const BILLING_SCAN: &str = "insert into private.billing_worker_audit(actor_id,action,resource_id) values($1::text::uuid,$2,$3::text::uuid)";

/// Publication is also an offer revision. The maintenance writer and the
/// command-side trigger fence must agree on the exact, single-row statement.
pub const SCHEDULED_OFFER_UPDATE: &str = "update portal_publication.publish set status=$1,lifecycle_version=$3 where lifecycle_version=$2 and status='draft'";
