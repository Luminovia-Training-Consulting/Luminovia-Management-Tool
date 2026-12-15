//! Fixed offline data access. No operator input is interpolated into SQL.
//! Mask licensed content before it leaves the database container.
use std::io::{self, Write};
pub(super) const SECTIONS: &[(&str, &str)] = &[
    (
        "metadata",
        r#"select identity.installation_id,identity.edition,licence.terms->>'release_commit' as release,
 transaction_timestamp() as captured_at,
 exists(select 1 from private.deletion_operations where status<>'completed') as pending
 from private.installation_identity identity
 join private.installation_verified_licence licence using (installation_id)
 where identity.singleton and identity.edition in ('customer-managed','customer-self-hosted')"#,
    ),
    (
        "organisations",
        r#"select id, name, country, time_zone, created_at, archived_at
  from public.organisations order by id"#,
    ),
    (
        "templates",
        r#"select template.id, template.title,
    case when template.building_block_source_id is null then template.description end as description,
    case when template.building_block_source_id is null then template.syllabus end as syllabus,
    case when template.building_block_source_id is null then template.prerequisites end as prerequisites,
    template.building_block_source_id is not null as bundled_template,
    template.created_at, template.archived_at
  from public.course_templates template
  where template.building_block_source_id is null
    or exists (select from public.course_runs course where course.template_id = template.id)
  order by template.id"#,
    ),
    (
        "courses",
        r#"select id, template_id, organisation_id, time_zone, created_at, delivery_type, venue,
    published, archived_at from public.course_runs order by id"#,
    ),
    (
        "classes",
        r#"select id, organisation_id, name from private.course_classes order by organisation_id, id"#,
    ),
    (
        "class_assignments",
        r#"select course_id, organisation_id, class_id, version
  from private.course_class_assignments order by course_id"#,
    ),
    (
        "sessions",
        r#"select id, course_run_id, starts_at, ends_at
  from public.course_sessions order by course_run_id, starts_at, id"#,
    ),
    (
        "participants",
        r#"select profile.id, profile.display_name, account.email, profile.luminovia_user_id,
    profile.locale, profile.time_zone, profile.active, profile.created_at
  from public.profiles profile
  join auth.users account on account.id = profile.id
  where exists (select from public.course_enrolments enrolment where enrolment.user_id = profile.id)
    or exists (select from private.company_participant_memberships membership where membership.user_id = profile.id)
  order by profile.id"#,
    ),
    (
        "participant_memberships",
        r#"select organisation_id, user_id, status, joined_at, removed_at, version
  from private.company_participant_memberships order by organisation_id, user_id"#,
    ),
    (
        "enrolments",
        r#"select course_run_id, user_id, status, created_at, updated_at
  from public.course_enrolments order by course_run_id, user_id"#,
    ),
    (
        "instructor_assignments",
        r#"select assignment.course_id, assignment.instructor_id, profile.display_name,
    assignment.created_at, assignment.released_at
  from private.academy_course_instructors assignment
  join public.profiles profile on profile.id = assignment.instructor_id
  order by assignment.course_id, assignment.instructor_id, assignment.claim_id"#,
    ),
    (
        "attendance",
        r#"select session_id, user_id, state, minutes, register_status, arrival_at, departure_at, version, updated_at
  from private.course_attendance order by session_id, user_id"#,
    ),
    (
        "completion",
        r#"select id, run_id, user_id, snapshot, created_at, revoked_at
  from private.course_completion_records order by run_id, user_id, id"#,
    ),
    (
        "attendance_evidence",
        r#"select id, session_id, resource_id, version_id, source, attached_at
  from private.course_attendance_evidence order by session_id, id"#,
    ),
    (
        "file_links",
        r#"select id, run_id, version_id, audience, category, created_at, removed_at
  from private.course_resources
  union all
  select id, run_id, version_id, audience, 'exam', created_at, removed_at
  from private.course_exam_documents
  order by run_id, id"#,
    ),
    (
        "course_submission_links",
        r#"select submission.run_id,document.owner_id,version.id version_id,version.created_at submitted_at
 from private.course_submissions submission
 join public.document_versions version on version.id=submission.version_id
 join public.documents document on document.id=version.document_id and document.current_version_id=version.id
 where submission.withdrawn_at is null and version.version=1 and version.status='clean'
 and version.sha256=submission.expected_sha256 and document.status='clean'
 and document.kind='participant_submission' and document.deleted_at is null
 and not exists(select from private.deletion_operations op where op.kind='document' and op.target_id=document.id)
 order by submission.run_id,version.created_at,version.id"#,
    ),
    (
        "files",
        r#"select version.id, version.document_id, version.version, version.object_path,
    version.original_name, version.mime_type, version.size_bytes, version.sha256,
    version.scanner_version, document.kind, document.scope, document.status as document_status,
    document.mime_type as document_mime, document.current_version_id=version.id as current_version,
    document.owner_id=version.uploaded_by as owner_matches,
    document.uploaded_by=version.uploaded_by as uploader_matches,
    case when document.kind='material' then
      exists(select from private.course_resources r where r.version_id=version.id and r.removed_at is null)
      else false end resource,
    case when document.kind='material' then
      exists(select from private.course_exam_documents r where r.version_id=version.id and r.removed_at is null)
      else false end exam,
    case when document.kind='material' then exists(select from private.course_attendance_evidence e
       join public.course_sessions s on s.id=e.session_id
       join private.academy_course_material_intake i on i.run_id=s.course_run_id
       and i.session_id=e.session_id and i.version_id=e.version_id
       where e.version_id=version.id and e.source='academy_scan' and i.purpose='attendance_evidence'
       and i.expected_sha256=version.sha256) else false end attendance_link
 from public.document_versions version join public.documents document on document.id=version.document_id
 where version.status='clean' and document.deleted_at is null
 and not exists(select from private.deletion_operations op where op.kind='document' and op.target_id=document.id)
 and (document.kind='material' or (document.kind='participant_submission' and document.current_version_id=version.id
    and document.status='clean' and version.version=1 and exists(select from private.course_submissions s
    where s.version_id=version.id and s.expected_sha256=version.sha256 and s.withdrawn_at is null)))
 order by version.id"#,
    ),
];
pub(super) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r"\set ON_ERROR_STOP on
begin isolation level repeatable read read only;
set local search_path = '';
set local statement_timeout = '5min';
set local time zone 'UTC';"
    )?;
    for (section, query) in SECTIONS {
        writeln!(
            w,
            r"\echo @{section}
select pg_catalog.row_to_json(item) from ({query}) item;"
        )?;
    }
    writeln!(
        w,
        r"commit;
\echo @complete"
    )
}
