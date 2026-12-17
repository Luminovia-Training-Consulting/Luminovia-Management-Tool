use luminovia_backend::invoice_repository::JobRevision;
use luminovia_backend::invoice_repository::{
    JobWrite, answer_signature, cancellation_signature, moderation_signature,
};
// Admit only the byte-identical complete CTE, retaining the old query test,
// role, request, row, depth and transaction markers of each related effect.
fn matching(statements: &[&str]) -> String {
    let hashes = statements
        .iter()
        .map(|q| format!("'{}'", super::single_capacity::capacity_fingerprint(q)))
        .collect::<Vec<_>>()
        .join(",");
    format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})")
}

pub(super) fn terms_commands() -> String {
    matching(&[
        sql::REVIEWED_UPDATED_BLOCK_EDIT_JOBS,
        luminovia_backend::invoice_repository::IntakeWrite::Edit.signature(),
        sql::REVIEWED_UPDATED_CORRECT_JOBS,
        JobRevision::Correct.signature(),
        sql::REVIEWED_UPDATED_CORRECT_JOBS_2,
        JobRevision::Pending.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER,
        JobRevision::Edit.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
        JobRevision::Transition.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_3,
        JobRevision::Rename.signature(),
        sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
        JobRevision::Status.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS,
        JobRevision::Replan.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS_2,
        JobRevision::Details.signature(),
        sql::REVIEWED_UPDATED_REPLAN_JOBS_3,
        JobRevision::Reprice.signature(),
        super::single_capacity::COMMISSION,
        luminovia_backend::invoice_repository::CapacityWrite::Commission.signature(),
    ])
}

// Exact pre-DAO gate accepted only as the installation predecessor.
pub(crate) fn prior_pin_guard(guard: &str) -> String {
    let mut old = guard.to_owned();
    for (needle, query) in [
        ("starts_with(current_query(),'insert into private.participant_assign_enrolments(')",sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS),
        ("starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')",sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION),
        ("starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$)",sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS),
    ] {
        old = old.replace(needle,&format!("({needle} or {})",matching(&[query])));
    }
    old
}
pub(crate) fn activity_guard(guard: &str) -> String {
    use luminovia_backend::invoice_repository::CourseWrite;
    let mut guarded = guard.to_owned();
    let (shift, directed) = luminovia_backend::invoice_repository::job_decision_signatures();
    let (remove, add) = luminovia_backend::invoice_repository::replanned_course_signatures();
    use luminovia_backend::invoice_repository::{TaxonomyWrite,AcademyWrite};
    let cert_statements = luminovia_backend::invoice_repository::certificate_activity_hooks()[0].3;
    let (report, verify) = luminovia_backend::invoice_repository::attendance_signatures();
    let [create_registration, update_registration, cancel_registration] = *luminovia_backend::invoice_repository::registration_statements();
    let alternatives: &[(&str, &[&str])] = &[
        ("starts_with(current_query(),'with changed as (insert into private.plan_cat_claims(')", &[luminovia_backend::invoice_repository::RecordedWrite::Claim.signature()]),
        ("starts_with(current_query(),'with changed as (update private.plan_cat_runs set published=true ')", &[luminovia_backend::invoice_repository::RecordedWrite::Publish.signature()]),
("starts_with(current_query(),'with changed as (insert into private.allocate_claims(')",&[luminovia_backend::invoice_repository::JobCommand::Claim.signature()]),
("starts_with(current_query(),'with changed as (insert into private.create_job_jobs(')",&[luminovia_backend::invoice_repository::JobCommand::Offer.signature()]),
("starts_with(current_query(),'with changed as (insert into private.create_job_requirements(')",&[luminovia_backend::invoice_repository::JobCommand::Requirements.signature()]),
("starts_with(current_query(),'with changed as (update private.lifecycle_runs set template_id=')",&[luminovia_backend::invoice_repository::JobCommand::EditRun.signature()]),
("starts_with(current_query(),'with added as (insert into private.lifecycle_course_slots(')",&[luminovia_backend::invoice_repository::JobCommand::Linked.signature()]),
        (
            "starts_with(current_query(),'with changed as (insert into private.enrol_write_registration(')",
            &[create_registration],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.path_enrol_courses(')",
            &[luminovia_backend::invoice_repository::ScopedWrite::path_signature()],
        ),
        (
            "starts_with(current_query(),'insert into private.ws_edit_attendance(')",
            &[report],
        ),
        (
            "starts_with(current_query(),'update private.ws_edit_attendance set state=')",
            &[verify],
        ),
        (
            "starts_with(current_query(),'update private.ws_edit_attendance set state=$1,minutes=$2,register_status=$3,')",
            &[verify],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(')",
            &cert_statements[..1],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_edit_cert(run_id,user_id,snapshot,academy_pdf_brand)')",
            &cert_statements[..1],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.ws_edit_cert set revoked_at=')",
            &cert_statements[1..2],
        ),
        (
            "starts_with(current_query(),'with changed as (insert into private.ws_lock_resource(')",
            &[luminovia_backend::invoice_repository::workspace_share_signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.archive_write_runs r set published=')"#,
            &[TaxonomyWrite::Batch.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.catalogue_course_runs set published=')"#,
            &[TaxonomyWrite::Visibility.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.academy_publish_run set published=true returning ')"#,
            &[AcademyWrite::Publish.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (update private.replan_courses set starts_at=')"#,
            &[shift],
        ),
        (
            r#"starts_with(current_query(),'with changed as (delete from private.replan_courses ')"#,
            &[remove],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.replan_courses(')"#,
            &[add],
        ),
        (
            r#"starts_with(current_query(),'with changed as (delete from private.correct_courses ')"#,
            &[JobWrite::RemoveCourse.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.correct_courses(')"#,
            &[JobWrite::Course.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (delete from private.lifecycle_course_slots ')"#,
            &[JobWrite::Unplan.signature()],
        ),
        (
            r#"starts_with(current_query(),'with changed as (insert into private.create_job_requests(')"#,
            &[JobWrite::Request.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.edit_run(')"#,
            &[sql::REVIEWED_CREATED_EDIT_RUN, CourseWrite::Create.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_run set template_id=')",
            &[CourseWrite::Edit.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_run set published=true where id=')",
            &[CourseWrite::Publish.signature()],
        ),
        (
            "starts_with(current_query(),'with changed as (update private.edit_template set title=')",
            &[CourseWrite::Template.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.calendar_new_run(')"#,
            &[
                sql::REVIEWED_CREATED_CALENDAR_NEW_RUN,
                sql::REVIEWED_CREATED_CALENDAR_NEW_RUN_2,
                CourseWrite::Copy.signature(),
                CourseWrite::Series.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.block_load_runs(')"#,
            &[sql::REVIEWED_CREATED_BLOCK_LOAD_RUNS, luminovia_backend::invoice_repository::IntakeWrite::BlockRun.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.duplicate_target(')"#,
            &[sql::REVIEWED_CREATED_DUPLICATE_TARGET,luminovia_backend::invoice_repository::JobCommand::Duplicate.signature()],
        ),
        (
            r#"starts_with(current_query(),'insert into private.create_job_runs(')"#,
            &[sql::REVIEWED_CREATED_CREATE_JOB_RUNS,luminovia_backend::invoice_repository::JobCommand::Run.signature()],
        ),
        (
            r#"starts_with(current_query(),$import$insert into private.import_runs
            ($import$)"#,
            &[sql::REVIEWED_CREATED_IMPORT_RUNS, luminovia_backend::invoice_repository::IntakeWrite::Run.signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.allocate_jobs set ')"#,
            &[
                sql::REVIEWED_UPDATED_ALLOCATE_JOBS,
                JobRevision::Allocate.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.release_write_jobs set ')"#,
            &[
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
            &[
                sql::REVIEWED_UPDATED_DISPATCH_WRITE_JOBS,
                JobRevision::Dispatch.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_jobs set ')"#,
            &[
                sql::REVIEWED_UPDATED_CREATE_JOB_JOBS,
                JobRevision::Created.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.market_write_jobs set ')"#,
            &[
                sql::REVIEWED_UPDATED_MARKET_WRITE_JOBS,
                JobRevision::Matching.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.market_write_offers set ')"#,
            &[
                sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS,
                JobRevision::Publication.signature(),
                sql::REVIEWED_UPDATED_MARKET_WRITE_OFFERS_2,
                JobRevision::Publish.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.correct_jobs set ')"#,
            &[
                sql::REVIEWED_UPDATED_CORRECT_JOBS,
                JobRevision::Correct.signature(),
                sql::REVIEWED_UPDATED_CORRECT_JOBS_2,
                JobRevision::Pending.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.replan_jobs set ')"#,
            &[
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
            &[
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
            &[sql::REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS,luminovia_backend::invoice_repository::JobCommand::Release.signature()],
        ),
        (
            r#"current_query()=$directed$update private.handoff_write_offers set status='accepted',accepted_claim_id=$2::text::uuid,accept_request_id=$3::text::uuid,resolved_at=$4::text::timestamptz where id=$1::text::uuid and status='accepting'$directed$"#,
            &[sql::REVIEWED_UPDATED_HANDOFF_WRITE_OFFERS_4, directed],
        ),
        (
            r#"current_query()=$stmt$update private.release_write_claims set status='cancelled' where status='confirmed'$stmt$"#,
            &[sql::REVIEWED_UPDATED_RELEASE_WRITE_CLAIMS,luminovia_backend::invoice_repository::JobCommand::Release.signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.enrol_write_registration set status=')"#,
            &[
                sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,
                sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION_2,
                update_registration, cancel_registration,
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.timed_schedule_settings set required=')"#,
            &[
                sql::REVIEWED_UPDATED_TIMED_SCHEDULE_SETTINGS,
                luminovia_backend::invoice_repository::timed_setting_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.exam_lock_settings set required=')"#,
            &[
                sql::REVIEWED_UPDATED_EXAM_LOCK_SETTINGS,
                luminovia_backend::invoice_repository::exam_requirement_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_requests set job_id=')"#,
            &[
                sql::REVIEWED_UPDATED_CREATE_JOB_REQUESTS,
                JobWrite::PublishRequest.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.request_write_publication set ')"#,
            &[
                sql::REVIEWED_UPDATED_REQUEST_WRITE_PUBLICATION,
                luminovia_backend::invoice_repository::request_publication_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.request_write_requests set ')"#,
            &[
                sql::REVIEWED_UPDATED_REQUEST_WRITE_REQUESTS,
                cancellation_signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'insert into private.participant_assign_enrolments(')"#,
            &[sql::REVIEWED_CREATED_PARTICIPANT_ASSIGN_ENROLMENTS, luminovia_backend::invoice_repository::ScopedWrite::Assign.signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.enrol_write_registration set status=$1,course_content_version=$2,')"#,
            &[sql::REVIEWED_UPDATED_ENROL_WRITE_REGISTRATION,update_registration],
        ),
        (
            r#"starts_with(current_query(),$insert$update private.participant_assign_enrolments set status='enrolled',course_content_version=$2,$insert$)"#,
            &[sql::REVIEWED_UPDATED_PARTICIPANT_ASSIGN_ENROLMENTS, luminovia_backend::invoice_repository::ScopedWrite::Restore.signature()],
        ),
        (
            r#"starts_with(current_query(),'update private.create_job_jobs set status=')"#,
            &[
                sql::REVIEWED_UPDATED_CREATE_JOB_JOBS,
                JobRevision::Created.signature(),
            ],
        ),
        (
            r#"starts_with(current_query(),'update private.lifecycle_offer set status=')"#,
            &[
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_2,
                JobRevision::Transition.signature(),
                sql::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
                JobRevision::Status.signature(),
            ],
        ),
    ];
    for &(original, statements) in alternatives {
        if guarded.contains(original) {
            guarded = guarded.replace(
                original,
                &format!("({original} or {})", matching(statements)),
            );
        }
    }
    guarded
}

// Some insert-only command views deliberately hide generated UUIDs. Keep
// those grants intact. The companion view can return keys to the activity
// CTE only, with the original login, route and row checks re-applied.
// Its result projection is fixed in the reviewed SQL and never includes
// the additional keys. A separate SELECT cannot pass the query check.
pub(crate) fn activity_view(
    out: &mut impl Write,
    gate: &str,
    permission: &str,
    name: &str,
    (_, fields, table, restriction, permissions): super::super::commands::Definition<&str>,
    enabled: bool,
) -> io::Result<()> {
    type Shape = (&'static str, &'static str, &'static str);
    let (expected, extra, grant, queries): (Shape, &str, &str, &[&str]) = match name {
        "academy_assign_job_sessions" => (
            (
                "public.job_sessions",
                "job_id,starts_at,ends_at",
                "select,insert",
            ),
            "id",
            "insert(job_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_ACADEMY_ASSIGN_JOB_SESSIONS,
                luminovia_backend::invoice_repository::AcademyWrite::Sessions.signature(),
            ],
        ),
        "block_load_slots" => (
            (
                "public.job_sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "insert",
            ),
            "id",
            "insert(job_id,course_session_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_BLOCK_LOAD_SLOTS,
                luminovia_backend::invoice_repository::slot_write::JobSlots::Block.signature(),
            ],
        ),
        "create_job_sessions" => (
            (
                "public.job_sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "insert",
            ),
            "id",
            "insert(job_id,course_session_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_CREATE_JOB_SESSIONS,
                JobWrite::Sessions.signature(),
            ],
        ),
        "cw_remove_file" => (
            (
                "private.course_submissions",
                "version_id,withdrawn_at",
                "select,update(withdrawn_at)",
            ),
            "run_id",
            "select,update(withdrawn_at)",
            &[sql::REVIEWED_UPDATED_CW_REMOVE_FILE],
        ),
        "duplicate_times" => (
            (
                "public.course_sessions",
                "course_run_id,starts_at,ends_at",
                "select,insert",
            ),
            "id",
            "insert(course_run_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_DUPLICATE_TIMES,
                JobWrite::DuplicateTimes.signature(),
            ],
        ),
        "filing_archive" => (
            (
                "public.documents",
                "id,deleted_at",
                "select,update(deleted_at)",
            ),
            "kind,scope",
            "select,update(deleted_at)",
            &[sql::REVIEWED_UPDATED_FILING_ARCHIVE, luminovia_backend::invoice_repository::ScopedWrite::Archive.signature()],
        ),
        "filing_owned" => (
            (
                "public.documents",
                "id,original_name,deleted_at",
                "select,update(original_name,deleted_at)",
            ),
            "kind,scope",
            "select,update(original_name,deleted_at)",
            &[
                sql::REVIEWED_UPDATED_FILING_OWNED, luminovia_backend::invoice_repository::ScopedWrite::Delete.signature(),
                sql::REVIEWED_UPDATED_FILING_OWNED_2, luminovia_backend::invoice_repository::ScopedWrite::Rename.signature(),
            ],
        ),
        "forum_edit_cleanup" => (
            (
                "public.forum_threads",
                "accepted_post_id,updated_at",
                "update(accepted_post_id,updated_at)",
            ),
            "id",
            "select,update(accepted_post_id,updated_at)",
            &[sql::REVIEWED_UPDATED_FORUM_EDIT_CLEANUP],
        ),
        "forum_moderate_thread" => (
            (
                "public.forum_threads",
                "locked,pinned,archived,updated_at",
                "select,update(locked,pinned,archived,updated_at)",
            ),
            "id",
            "select,update(locked,pinned,archived,updated_at)",
            &[sql::REVIEWED_UPDATED_FORUM_MODERATE_THREAD],
        ),
        "forum_select_answer" => (
            (
                "public.forum_threads",
                "accepted_post_id,updated_at",
                "update(accepted_post_id,updated_at)",
            ),
            "id",
            "select,update(accepted_post_id,updated_at)",
            &[sql::REVIEWED_UPDATED_FORUM_SELECT_ANSWER],
        ),
        "import_slots" => (
            (
                "public.job_sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "select,insert",
            ),
            "id",
            "insert(job_id,course_session_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_IMPORT_SLOTS,
                luminovia_backend::invoice_repository::slot_write::JobSlots::Import.signature(),
            ],
        ),
        "import_uploads" => (
            (
                "public.documents",
                "id,current_version_id,scope,job_id,client_id,uploaded_by",
                "select,update(scope,job_id)",
            ),
            "kind",
            "select,update(scope,job_id)",
            &[sql::REVIEWED_UPDATED_IMPORT_UPLOADS, luminovia_backend::invoice_repository::IntakeWrite::Material.signature()],
        ),
        "material_restore_file" => (
            (
                "public.documents",
                "id,deleted_at",
                "select,update(deleted_at)",
            ),
            "kind,scope",
            "select,update(deleted_at)",
            &[sql::REVIEWED_UPDATED_MATERIAL_RESTORE_FILE, luminovia_backend::invoice_repository::material_restore_statement()],
        ),
        "materials_edit_enrolled" => (
            (
                "public.course_enrolments",
                "user_id,course_content_version",
                "select,update(course_content_version)",
            ),
            "course_run_id",
            "select,update(course_content_version)",
            &[
                sql::REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED, luminovia_backend::invoice_repository::ScopedWrite::Migrate.signature(),
                sql::REVIEWED_UPDATED_MATERIALS_EDIT_ENROLLED_2, luminovia_backend::invoice_repository::ScopedWrite::Pin.signature(),
            ],
        ),
        "participant_class_membership" => (
            (
                "private.company_participant_memberships",
                "version,class_id",
                "select,update(version,class_id)",
            ),
            "organisation_id,user_id",
            "select,update(version,class_id)",
            &[sql::REVIEWED_UPDATED_PARTICIPANT_CLASS_MEMBERSHIP, luminovia_backend::invoice_repository::ScopedWrite::Class.signature()],
        ),
        "plan_cat_slots" => (
            (
                "public.job_sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "select,insert",
            ),
            "id",
            "insert(job_id,course_session_id,starts_at,ends_at),select(id)",
            luminovia_backend::invoice_repository::plan_activity_signatures(name),
        ),
        "plan_cat_uploads" => (
            (
                "public.documents",
                "id,current_version_id,scope,job_id,client_id,uploaded_by",
                "select,update(scope,job_id)",
            ),
            "kind",
            "select,update(scope,job_id)",
            luminovia_backend::invoice_repository::plan_activity_signatures(name),
        ),
        "progress_set_pin" => (
            (
                "public.course_enrolments",
                "course_completion_policy_version",
                "update(course_completion_policy_version)",
            ),
            "course_run_id,user_id",
            "select,update(course_completion_policy_version)",
            luminovia_backend::invoice_repository::policy_pin_statements(),
        ),
        "receivable_classify" => (
            ("public.documents", "id,kind", "select,update(kind)"),
            "scope",
            "select,update(kind)",
            &[sql::REVIEWED_UPDATED_RECEIVABLE_CLASSIFY, luminovia_backend::invoice_repository::ScopedWrite::Classify.signature()],
        ),
        "sick_times" => (
            (
                "public.job_sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "insert",
            ),
            "id",
            "insert(job_id,course_session_id,starts_at,ends_at),select(id)",
            &[
                sql::REVIEWED_CREATED_SICK_TIMES,
                JobRevision::Replacement.signature(),
            ],
        ),
        "wiki_author_revision" => (
            (
                "public.wiki_revisions",
                "page_id,version,title,locale,category_id,content,content_text,editor_id,published",
                "insert",
            ),
            "id",
            "insert(page_id,version,title,locale,category_id,content,content_text,editor_id,published),select(id)",
            &[sql::REVIEWED_CREATED_WIKI_AUTHOR_REVISION],
        ),
        _ => return Ok(()),
    };
    if (table, fields, permissions) != expected {
        return Err(io::Error::other("unexpected activity relation"));
    }
    let mut queries = queries.to_vec();
    match name {
        "forum_edit_cleanup" => queries.push(luminovia_backend::invoice_repository::forum_cleanup_signature()),
        "cw_remove_file" => queries.push(luminovia_backend::invoice_repository::withdraw_submission_signature()),
        "wiki_author_revision" => queries.extend_from_slice(statements_for(
            luminovia_backend::invoice_repository::wiki_activity_hooks(),
            "public.wiki_revisions",
        )?),
        "forum_moderate_thread" => queries.push(moderation_signature()),
        "forum_select_answer" => queries.push(answer_signature()),
        _ => {}
    }
    let query = matching(&queries);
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

#[test]
fn guarded_job_effects_keep_legacy_paths_and_match_each_typed_writer() {
    for (prefix, writer) in [
        (
            "with changed as (delete from private.correct_courses ",
            JobWrite::RemoveCourse,
        ),
        (
            "with changed as (insert into private.correct_courses(",
            JobWrite::Course,
        ),
        (
            "with changed as (delete from private.lifecycle_course_slots ",
            JobWrite::Unplan,
        ),
        (
            "with changed as (insert into private.create_job_requests(",
            JobWrite::Request,
        ),
        (
            "update private.create_job_requests set job_id=",
            JobWrite::PublishRequest,
        ),
    ] {
        let old = format!("starts_with(current_query(),'{prefix}')");
        let guarded = activity_guard(&old);
        assert!(guarded.contains(&old));
        assert!(guarded.contains(&format!(
            "{:x}",
            Sha256::digest(writer.signature().as_bytes())
        )));
    }
}
