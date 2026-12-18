//! Pinned historical query-prefix allowlists and activity view DDL templates.
//! Each `starts_with(current_query(), ...)` and `current_query()=...` string
//! is matched byte-for-byte against installed triggers and legacy writers.
use super::sql;
use luminovia_backend::invoice_repository::{
    AcademyWrite, IntakeWrite, JobCommand, JobRevision, JobWrite, RecordedWrite, ScopedWrite,
    TaxonomyWrite,
};
use std::io::{self, Write};

/// Render the PostgreSQL SHA-256 `current_query()` allowlist predicate.
pub(super) fn matching(statements: &[&str]) -> String {
    let hashes = statements
        .iter()
        .map(|q| {
            format!(
                "'{}'",
                super::super::single_capacity::capacity_fingerprint(q)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    // `current_query()` hash predicates in trigger WHEN / view guards cannot use sea-query builders.
    format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})")
}

// Historical pre-DAO `starts_with` pins kept byte-identical for upgrade compatibility.
pub(super) fn prior_pin_pairs() -> [(&'static str, &'static str); 3] {
    [
        (
            "starts_with(current_query(),'insert into private.participant_assign_enrolments(')",
            sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,
        ),
        (
            "starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')",
            sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
        ),
        (
            "starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$)",
            sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS,
        ),
    ]
}

pub(super) struct ActivitySignatures {
    pub create_registration: &'static str,
    pub update_registration: &'static str,
    pub cancel_registration: &'static str,
    pub report: &'static str,
    pub verify: &'static str,
    pub cert_statements: &'static [&'static str],
    pub shift: &'static str,
    pub remove: &'static str,
    pub add: &'static str,
    pub directed: &'static str,
}

fn workspace_and_course_alternatives(
    sigs: &ActivitySignatures,
) -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "starts_with(current_query(),'with changed as (insert into private.plan_cat_claims(')",
            vec![RecordedWrite::Claim.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.plan_cat_runs set published=true ')",
            vec![RecordedWrite::Publish.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.allocate_claims(')",
            vec![JobCommand::Claim.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.create_job_jobs(')",
            vec![JobCommand::Offer.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.create_job_requirements(')",
            vec![JobCommand::Requirements.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.lifecycle_runs set template_id=')",
            vec![JobCommand::EditRun.signature()],
        ),
        (
            "starts_with(current_query(),'with added as (insert into private.lifecycle_course_slots(')",
            vec![JobCommand::Linked.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(')",
            vec![sigs.create_registration],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.path_enrol_courses(')",
            vec![ScopedWrite::path_signature()],
        ),
        (
            "starts_with(current_query(),'insert into private.ws_edit_attendance(')",
            vec![sigs.report],
        ),
        (
            "starts_with(current_query(),'update private.ws_edit_attendance set state=')",
            vec![sigs.verify],
        ),
        (
            "starts_with(current_query(),'update private.ws_edit_attendance set state=$1,minutes=$2,register_status=$3,')",
            vec![sigs.verify],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(')",
            sigs.cert_statements[..1].to_vec(),
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(run_id,user_id,snapshot,academy_pdf_brand)')",
            sigs.cert_statements[..1].to_vec(),
        ),
        (
            "starts_with(current_query(),'with changed as (update private.ws_edit_cert set revoked_at=')",
            sigs.cert_statements[1..2].to_vec(),
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_lock_resource(')",
            vec![luminovia_backend::invoice_repository::workspace_share_signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.archive_write_runs r set published=')"#,
            vec![TaxonomyWrite::Batch.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.catalogue_course_runs set published=')"#,
            vec![TaxonomyWrite::Visibility.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.academy_publish_run set published=true returning ')"#,
            vec![AcademyWrite::Publish.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.replan_courses set starts_at=')"#,
            vec![sigs.shift],
        ),
        (
            r#"starts_with(current_query(),'with changed as (delete from private.replan_courses ')"#,
            vec![sigs.remove],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.replan_courses(')"#,
            vec![sigs.add],
        ),
    ]
}

fn run_and_import_alternatives() -> Vec<(&'static str, Vec<&'static str>)> {
    use luminovia_backend::invoice_repository::CourseWrite;
    vec![
        (
            r#"starts_with(current_query(),'with changed as (delete from private.correct_courses ')"#,
            vec![JobWrite::RemoveCourse.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.correct_courses(')"#,
            vec![JobWrite::Course.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (delete from private.lifecycle_course_slots ')"#,
            vec![JobWrite::Unplan.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.create_job_requests(')"#,
            vec![JobWrite::Request.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.edit_run(')"#,
            vec![
                sql::REVIEWED_CREATED_EDIT_RUN,
                CourseWrite::Create.signature(),
            ],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_run set template_id=')",
            vec![CourseWrite::Edit.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_run set published=true where id=')",
            vec![CourseWrite::Publish.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_template set title=')",
            vec![CourseWrite::Template.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.calendar_new_run(')"#,
            vec![
                sql::REVIEWED_CREATED_CALENDAR_NEW_RUN,
                sql::REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
                CourseWrite::Copy.signature(),
                CourseWrite::Series.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.block_load_runs(')"#,
            vec![
                sql::REVIEWED_CREATED_BLOCK_LOAD_RUNS,
                IntakeWrite::BlockRun.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.duplicate_target(')"#,
            vec![
                sql::REVIEWED_CREATED_DUPLICATE_TARGET,
                JobCommand::Duplicate.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.create_job_runs(')"#,
            vec![
                sql::REVIEWED_CREATED_CREATE_JOB_RUNS,
                JobCommand::Run.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),$import$insert into private.import_runs
            ($import$)"#,
            vec![
                sql::REVIEWED_CREATED_IMPORT_RUNS,
                IntakeWrite::Run.signature(),
            ],
        ),
    ]
}

fn job_update_alternatives(directed: &'static str) -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            r#"starts_with(current_query(),'update private.allocate_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_ALLOCATE_JOBS,
                JobRevision::Allocate.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.release_write_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS,
                JobRevision::Release.signature(),
                sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_2,
                JobRevision::ClearDeadline.signature(),
                sql::REVIEWED_UPDATED_RELEASE_WRITE_JOBS_3,
                JobRevision::Reopen.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.dispatch_write_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_DISPATCH_WRITE_JOBS,
                JobRevision::Dispatch.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_CREATE_JOB_JOBS,
                JobRevision::Created.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.market_write_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_MARKET_WRITE_JOBS,
                JobRevision::Matching.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.market_write_offers set ')"#,
            vec![
                sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS,
                JobRevision::Publication.signature(),
                sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
                JobRevision::Publish.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.correct_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_CORRECT_JOBS,
                JobRevision::Correct.signature(),
                sql::REVIEWED_UPDATED_CORRECT_JOBS_2,
                JobRevision::Pending.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.replan_jobs set ')"#,
            vec![
                sql::REVIEWED_UPDATED_REPLAN_JOBS,
                JobRevision::Replan.signature(),
                sql::REVIEWED_UPDATED_REPLAN_JOBS_2,
                JobRevision::Details.signature(),
                sql::REVIEWED_UPDATED_REPLAN_JOBS_3,
                JobRevision::Reprice.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.lifecycle_offer set ')"#,
            vec![
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER,
                JobRevision::Edit.signature(),
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
                JobRevision::Transition.signature(),
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_3,
                JobRevision::Rename.signature(),
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
                JobRevision::Status.signature(),
            ],
        ),
        (
            r#"current_query()=$cancel$update private.release_write_claims set status='cancelled' where status='confirmed'$cancel$"#,
            vec![
                sql::REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS,
                JobCommand::Release.signature(),
            ],
        ),
        (
            r#"current_query()=$directed$update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'$directed$"#,
            vec![sql::REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_4, directed],
        ),
        (
            r#"current_query()=$stmt$update private.release_write_claims set status='cancelled' where status='confirmed'$stmt$"#,
            vec![
                sql::REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS,
                JobCommand::Release.signature(),
            ],
        ),
    ]
}

fn registration_and_tail_alternatives(
    update_registration: &'static str,
    cancel_registration: &'static str,
) -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            r#"starts_with(current_query(),'update private.enrol_write_registration set status=')"#,
            vec![
                sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
                sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,
                update_registration,
                cancel_registration,
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.timed_schedule_settings set required=')"#,
            vec![
                sql::REVIEWED_UPDATED_TIMED_SCHEDULE_SETTINGS,
                luminovia_backend::invoice_repository::timed_setting_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.exam_lock_settings set required=')"#,
            vec![
                sql::REVIEWED_UPDATED_EXAM_LOCK_SETTINGS,
                luminovia_backend::invoice_repository::exam_requirement_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_requests set job_id=')"#,
            vec![
                sql::REVIEWED_UPDATED_CREATE_JOB_REQUESTS,
                JobWrite::PublishRequest.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.request_write_publication set ')"#,
            vec![
                sql::REVIEWED_UPDATED_REQUEST_WRITE_PUBLICATION,
                luminovia_backend::invoice_repository::request_publication_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.request_write_requests set ')"#,
            vec![
                sql::REVIEWED_UPDATED_REQUEST_WRITE_REQUESTS,
                luminovia_backend::invoice_repository::cancellation_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.participant_assign_enrolments(')"#,
            vec![
                sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS,
                ScopedWrite::Assign.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')"#,
            vec![
                sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
                update_registration,
            ],
        ),
        (
            r#"starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$)"#,
            vec![
                sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS,
                ScopedWrite::Restore.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_jobs set status=')"#,
            vec![
                sql::REVIEWED_UPDATED_CREATE_JOB_JOBS,
                JobRevision::Created.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.lifecycle_offer set status=')"#,
            vec![
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
                JobRevision::Transition.signature(),
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
                JobRevision::Status.signature(),
            ],
        ),
    ]
}

// Historical pre-DAO trigger prefix and exact-query pins matched against `current_query()`.
pub(super) fn activity_alternatives(
    sigs: ActivitySignatures,
) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut alternatives = Vec::with_capacity(58);
    alternatives.extend(workspace_and_course_alternatives(&sigs));
    alternatives.extend(run_and_import_alternatives());
    alternatives.extend(job_update_alternatives(sigs.directed));
    alternatives.extend(registration_and_tail_alternatives(
        sigs.update_registration,
        sigs.cancel_registration,
    ));
    alternatives
}

pub(super) struct ActivityView<'a> {
    pub name: &'a str,
    pub fields: &'a str,
    pub extra: &'a str,
    pub table: &'a str,
    pub gate: &'a str,
    pub query: &'a str,
    pub permission: &'a str,
    pub restriction: &'a str,
    pub grant: &'a str,
    pub enabled: bool,
}

/// Emit the companion activity view DDL and optional authenticated grant.
pub(super) fn write_activity_view_ddl(
    out: &mut impl Write,
    view: ActivityView<'_>,
) -> io::Result<()> {
    let ActivityView {
        name,
        fields,
        extra,
        table,
        gate,
        query,
        permission,
        restriction,
        grant,
        enabled,
    } = view;
    // View DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        r#"create or replace view private.act_{name} with(security_barrier=true) as
 select {fields},{extra} from {table}
 where {gate} and current_user='authenticated'::name and pg_trigger_depth()=0
 and {query} and ({permission}) and ({restriction}) with local check option;
revoke all on private.act_{name} from public,anon,authenticated,service_role;"#
    )?;
    if enabled {
        writeln!(out, "grant {grant} on private.act_{name} to authenticated;")?;
    }
    Ok(())
}
