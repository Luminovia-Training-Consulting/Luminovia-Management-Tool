//! Offline emitter for optional additive DBA read-performance indexes.
//! Contains zero SQLx calls; operators run the emitted DDL outside any
//! transaction block because PostgreSQL forbids concurrent index builds inside
//! an open transaction.
use std::io::{self, Write};

pub(crate) struct DbaIndex {
    pub(crate) name: &'static str,
    pub(crate) table: &'static str,
    pub(crate) statement: &'static str,
}

const HEADER: &str = "\
-- Luminovia additive DBA read-performance indexes and table tuning (storage-d9d0bed6-v1).\n\
-- Run outside a transaction block: psql -v ON_ERROR_STOP=1 -f <file>\n\
-- Every index is idempotent and non-blocking (CONCURRENTLY IF NOT EXISTS).\n\
-- Trigram indexes use extensions.gin_trgm_ops (pg_trgm installed in schema extensions by baseline migration).\n\
-- Table storage options (autovacuum_*, fillfactor) update catalog metadata without rewriting existing rows.\n";

pub(crate) const DBA_INDEXES: &[DbaIndex] = &[
    DbaIndex {
        name: "idx_course_runs_org_created_live",
        table: "public.course_runs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_runs_org_created_live ON public.course_runs (organisation_id, created_at DESC, id DESC) WHERE archived_at IS NULL AND organisation_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_course_runs_template_live",
        table: "public.course_runs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_runs_template_live ON public.course_runs (template_id, created_at DESC, id DESC) WHERE archived_at IS NULL;",
    },
    DbaIndex {
        name: "idx_course_sessions_ends_starts",
        table: "public.course_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_sessions_ends_starts ON public.course_sessions (ends_at, starts_at, course_run_id);",
    },
    DbaIndex {
        name: "idx_course_sessions_starts_ends",
        table: "public.course_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_sessions_starts_ends ON public.course_sessions (starts_at, ends_at, course_run_id);",
    },
    DbaIndex {
        name: "idx_global_events_published_ends_starts",
        table: "public.global_events",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_global_events_published_ends_starts ON public.global_events (ends_at, starts_at, id) WHERE published AND archived_at IS NULL;",
    },
    DbaIndex {
        name: "idx_personal_events_user_end_start",
        table: "public.personal_events",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_personal_events_user_end_start ON public.personal_events (user_id, ends_at, starts_at, id);",
    },
    DbaIndex {
        name: "idx_job_sessions_course_session",
        table: "public.job_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_job_sessions_course_session ON public.job_sessions (course_session_id) WHERE course_session_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_job_sessions_starts_ends",
        table: "public.job_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_job_sessions_starts_ends ON public.job_sessions (starts_at, ends_at, job_id);",
    },
    DbaIndex {
        name: "idx_jobs_published_deadline",
        table: "public.jobs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_jobs_published_deadline ON public.jobs (claim_deadline, created_at DESC, id DESC) WHERE status = 'published';",
    },
    DbaIndex {
        name: "idx_jobs_created_by",
        table: "public.jobs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_jobs_created_by ON public.jobs (created_by) WHERE created_by IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_course_templates_live_created",
        table: "public.course_templates",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_templates_live_created ON public.course_templates (created_at DESC, id DESC) WHERE archived_at IS NULL;",
    },
    DbaIndex {
        name: "idx_course_templates_owner_live",
        table: "public.course_templates",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_templates_owner_live ON public.course_templates (owner_organisation_id, created_at DESC, id DESC) WHERE archived_at IS NULL AND owner_organisation_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_assignment_sessions_active_lecturer_window",
        table: "public.assignment_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_assignment_sessions_active_lecturer_window ON public.assignment_sessions (lecturer_id, ends_at, starts_at, claim_id) WHERE released_at IS NULL;",
    },
    DbaIndex {
        name: "idx_assignment_sessions_active_starts",
        table: "public.assignment_sessions",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_assignment_sessions_active_starts ON public.assignment_sessions (starts_at, ends_at, claim_id) WHERE released_at IS NULL;",
    },
    DbaIndex {
        name: "idx_job_claims_confirmed_lecturer_job",
        table: "public.job_claims",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_job_claims_confirmed_lecturer_job ON public.job_claims (lecturer_id, job_id) WHERE status = 'confirmed';",
    },
    DbaIndex {
        name: "idx_job_claims_contract",
        table: "public.job_claims",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_job_claims_contract ON public.job_claims (contract_id) WHERE contract_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_course_enrolments_run_status_user",
        table: "public.course_enrolments",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_enrolments_run_status_user ON public.course_enrolments (course_run_id, status, user_id);",
    },
    DbaIndex {
        name: "idx_company_participant_memberships_active_org",
        table: "private.company_participant_memberships",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_company_participant_memberships_active_org ON private.company_participant_memberships (organisation_id, user_id) WHERE status = 'active';",
    },
    DbaIndex {
        name: "idx_company_participant_memberships_invitation",
        table: "private.company_participant_memberships",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_company_participant_memberships_invitation ON private.company_participant_memberships (invitation_id) WHERE invitation_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_academy_course_instructors_active_instructor",
        table: "private.academy_course_instructors",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_academy_course_instructors_active_instructor ON private.academy_course_instructors (instructor_id, course_id) WHERE released_at IS NULL;",
    },
    DbaIndex {
        name: "idx_academy_course_instructors_assigned_by",
        table: "private.academy_course_instructors",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_academy_course_instructors_assigned_by ON private.academy_course_instructors (assigned_by);",
    },
    DbaIndex {
        name: "idx_lecturer_topics_topic_user",
        table: "public.lecturer_topics",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_lecturer_topics_topic_user ON public.lecturer_topics (topic_id, user_id);",
    },
    DbaIndex {
        name: "idx_lecturer_topics_verified_valid",
        table: "public.lecturer_topics",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_lecturer_topics_verified_valid ON public.lecturer_topics (topic_id, valid_until, user_id) WHERE verified;",
    },
    DbaIndex {
        name: "idx_invitation_requests_org_created",
        table: "public.invitation_requests",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_invitation_requests_org_created ON public.invitation_requests (organisation_id, created_at DESC, id) WHERE organisation_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_invitation_requests_auth_user",
        table: "public.invitation_requests",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_invitation_requests_auth_user ON public.invitation_requests (auth_user_id) WHERE auth_user_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_global_events_published_range_gist",
        table: "public.global_events",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_global_events_published_range_gist ON public.global_events USING gist (tstzrange(starts_at, ends_at, '[)')) WHERE published AND archived_at IS NULL;",
    },
    DbaIndex {
        name: "idx_work_tasks_created_live",
        table: "private.work_tasks",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_work_tasks_created_live ON private.work_tasks (created_at DESC, id DESC);",
    },
    DbaIndex {
        name: "idx_work_tasks_state_created",
        table: "private.work_tasks",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_work_tasks_state_created ON private.work_tasks (state, created_at DESC, id DESC);",
    },
    DbaIndex {
        name: "idx_work_task_history_task_id",
        table: "private.work_task_history",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_work_task_history_task_id ON private.work_task_history (task_id, id DESC);",
    },
    DbaIndex {
        name: "idx_chat_reply_requests_reply_id",
        table: "private.chat_reply_requests",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_chat_reply_requests_reply_id ON private.chat_reply_requests (reply_id);",
    },
    DbaIndex {
        name: "idx_support_attachments_ticket_id",
        table: "private.support_attachments",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_support_attachments_ticket_id ON private.support_attachments (ticket_id);",
    },
    DbaIndex {
        name: "idx_support_tickets_updated_id",
        table: "private.support_tickets",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_support_tickets_updated_id ON private.support_tickets (updated_at DESC, id DESC);",
    },
    DbaIndex {
        name: "idx_accounting_customer_items_invoice_id",
        table: "private.accounting_customer_items",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_accounting_customer_items_invoice_id ON private.accounting_customer_items (invoice_id);",
    },
    DbaIndex {
        name: "idx_invoices_document_version_id",
        table: "public.invoices",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_invoices_document_version_id ON public.invoices (document_version_id);",
    },
    DbaIndex {
        name: "idx_contracts_document_version_id",
        table: "public.contracts",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_contracts_document_version_id ON public.contracts (document_version_id) WHERE document_version_id IS NOT NULL;",
    },
    DbaIndex {
        name: "idx_wiki_revision_attachments_version_id",
        table: "private.wiki_revision_attachments",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_wiki_revision_attachments_version_id ON private.wiki_revision_attachments (version_id);",
    },
    DbaIndex {
        name: "idx_course_resources_version_id",
        table: "private.course_resources",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_resources_version_id ON private.course_resources (version_id);",
    },
    DbaIndex {
        name: "idx_course_attendance_evidence_version_id",
        table: "private.course_attendance_evidence",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_attendance_evidence_version_id ON private.course_attendance_evidence (version_id);",
    },
    DbaIndex {
        name: "idx_chat_topic_invitations_invitee_id",
        table: "private.chat_topic_invitations",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_chat_topic_invitations_invitee_id ON private.chat_topic_invitations (invitee_id);",
    },
    DbaIndex {
        name: "idx_notification_push_outbox_subscription_id",
        table: "private.notification_push_outbox",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_notification_push_outbox_subscription_id ON private.notification_push_outbox (subscription_id);",
    },
    // Hot ILIKE search columns (pg_trgm installed in schema extensions by baseline migration).
    DbaIndex {
        name: "idx_jobs_title_trgm",
        table: "public.jobs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_jobs_title_trgm ON public.jobs USING gin (title extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_course_templates_title_trgm",
        table: "public.course_templates",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_templates_title_trgm ON public.course_templates USING gin (title extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_organisations_name_trgm",
        table: "public.organisations",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_organisations_name_trgm ON public.organisations USING gin (name extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_course_runs_venue_trgm",
        table: "public.course_runs",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_course_runs_venue_trgm ON public.course_runs USING gin (venue extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_profiles_display_name_trgm",
        table: "public.profiles",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_profiles_display_name_trgm ON public.profiles USING gin (display_name extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_profiles_luminovia_user_id_trgm",
        table: "public.profiles",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_profiles_luminovia_user_id_trgm ON public.profiles USING gin (luminovia_user_id extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_invoices_number_trgm",
        table: "public.invoices",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_invoices_number_trgm ON public.invoices USING gin (number extensions.gin_trgm_ops);",
    },
    DbaIndex {
        name: "idx_accounting_customer_invoices_number_trgm",
        table: "private.accounting_customer_invoices",
        statement: "CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_accounting_customer_invoices_number_trgm ON private.accounting_customer_invoices USING gin (number extensions.gin_trgm_ops);",
    },
];

pub(crate) struct DbaTableTuning {
    pub(crate) table: &'static str,
    pub(crate) options: &'static str,
    pub(crate) reason: &'static str,
}

// Conservative autovacuum and fillfactor settings for high-churn KVM-2 tables.
// Kept separate from DBA_INDEXES so index statement checks remain exact.
pub(crate) const DBA_TABLE_TUNING: &[DbaTableTuning] = &[
    DbaTableTuning {
        table: "private.company_course_webhook_deliveries",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50, fillfactor = 85",
        reason: "webhook queue leases, retries, and retention deletes",
    },
    DbaTableTuning {
        table: "private.notification_push_outbox",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50, fillfactor = 85",
        reason: "push outbox lease and state transitions",
    },
    DbaTableTuning {
        table: "private.notification_email_outbox",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50, fillfactor = 85",
        reason: "email outbox lease and state transitions",
    },
    DbaTableTuning {
        table: "private.login_attempt_budget",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50, fillfactor = 80",
        reason: "frequent login counter updates and 5-minute window pruning",
    },
    DbaTableTuning {
        table: "private.deletion_plans",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50",
        reason: "short-lived deletion plans pruned on 15-minute schedule",
    },
    DbaTableTuning {
        table: "private.deletion_permits",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_threshold = 50, autovacuum_analyze_threshold = 50",
        reason: "short-lived deletion permits pruned on 15-minute schedule",
    },
    DbaTableTuning {
        table: "private.administration_activity",
        options: "autovacuum_vacuum_scale_factor = 0.1, autovacuum_analyze_scale_factor = 0.05",
        reason: "append-heavy audit log with periodic retention deletes",
    },
    DbaTableTuning {
        table: "private.work_tasks",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, fillfactor = 90",
        reason: "frequent task state/version updates and chat source detaches",
    },
    DbaTableTuning {
        table: "private.support_tickets",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, fillfactor = 90",
        reason: "frequent status, assignment, and updated_at updates",
    },
    DbaTableTuning {
        table: "public.notifications",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02, fillfactor = 90",
        reason: "high insert/read_at update rate and chat retention deletes",
    },
    DbaTableTuning {
        table: "public.messages",
        options: "autovacuum_vacuum_scale_factor = 0.05, autovacuum_analyze_scale_factor = 0.02",
        reason: "retention deletes and GIN trigram pending-list cleanup",
    },
];

pub(crate) fn render() -> String {
    let mut out = String::from(HEADER);
    for idx in DBA_INDEXES {
        out.push_str("-- ");
        out.push_str(idx.table);
        out.push_str(": ");
        out.push_str(idx.name);
        out.push('\n');
        out.push_str(idx.statement);
        out.push('\n');
    }
    out.push_str("\n-- Table storage and autovacuum tuning (KVM-2 defaults)\n");
    for tuning in DBA_TABLE_TUNING {
        out.push_str("-- ");
        out.push_str(tuning.table);
        out.push_str(": ");
        out.push_str(tuning.reason);
        out.push('\n');
        out.push_str("ALTER TABLE ");
        out.push_str(tuning.table);
        out.push_str(" SET (");
        out.push_str(tuning.options);
        out.push_str(");\n");
    }
    out
}

pub(crate) fn emit(out: &mut impl Write) -> io::Result<()> {
    out.write_all(render().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn emitted_indexes_are_concurrent_idempotent_and_cover_hot_tables() {
        let mut names = BTreeSet::new();
        let mut tables = BTreeSet::new();
        for idx in DBA_INDEXES {
            assert!(
                idx.name.len() <= 63,
                "index name exceeds 63 bytes: {}",
                idx.name
            );
            assert!(names.insert(idx.name), "duplicate index name: {}", idx.name);
            tables.insert(idx.table);
            let expected_btree = format!(
                "CREATE INDEX CONCURRENTLY IF NOT EXISTS {} ON {} (",
                idx.name, idx.table
            );
            let expected_gist = format!(
                "CREATE INDEX CONCURRENTLY IF NOT EXISTS {} ON {} USING gist (",
                idx.name, idx.table
            );
            let expected_gin = format!(
                "CREATE INDEX CONCURRENTLY IF NOT EXISTS {} ON {} USING gin (",
                idx.name, idx.table
            );
            assert!(
                idx.statement.starts_with(&expected_btree)
                    || idx.statement.starts_with(&expected_gist)
                    || idx.statement.starts_with(&expected_gin),
                "unexpected statement prefix for {}: {}",
                idx.name,
                idx.statement
            );
            assert!(
                idx.statement.ends_with(';'),
                "missing trailing semicolon for {}",
                idx.name
            );
        }
        for table in [
            "public.course_runs",
            "public.course_sessions",
            "public.global_events",
            "public.personal_events",
            "public.job_sessions",
            "public.jobs",
            "public.course_templates",
            "public.assignment_sessions",
            "public.job_claims",
            "public.course_enrolments",
            "private.company_participant_memberships",
            "private.academy_course_instructors",
            "public.lecturer_topics",
            "public.invitation_requests",
            "private.work_tasks",
            "private.work_task_history",
            "private.chat_reply_requests",
            "private.support_attachments",
            "private.support_tickets",
            "private.accounting_customer_items",
            "public.invoices",
            "public.contracts",
            "private.wiki_revision_attachments",
            "private.course_resources",
            "private.course_attendance_evidence",
            "private.chat_topic_invitations",
            "private.notification_push_outbox",
            "public.organisations",
            "public.profiles",
            "private.accounting_customer_invoices",
        ] {
            assert!(tables.contains(table), "missing DBA index for {table}");
        }
        let mut tuned_tables = BTreeSet::new();
        for tuning in DBA_TABLE_TUNING {
            assert!(
                tuning.table.starts_with("public.") || tuning.table.starts_with("private."),
                "unqualified table in tuning: {}",
                tuning.table
            );
            assert!(
                tuned_tables.insert(tuning.table),
                "duplicate table tuning: {}",
                tuning.table
            );
            assert!(
                !tuning.options.is_empty() && !tuning.options.ends_with(';'),
                "invalid options syntax for {}",
                tuning.table
            );
        }
        let mut buf = Vec::new();
        assert!(emit(&mut buf).is_ok());
        let script = String::from_utf8(buf).unwrap_or_default();
        assert!(!script.contains("BEGIN;"));
        assert!(!script.contains("COMMIT;"));
        assert_eq!(
            script
                .lines()
                .filter(|line| line.starts_with("CREATE INDEX "))
                .count(),
            DBA_INDEXES.len()
        );
        assert_eq!(
            script
                .lines()
                .filter(|line| line.starts_with("ALTER TABLE "))
                .count(),
            DBA_TABLE_TUNING.len()
        );
    }
}
