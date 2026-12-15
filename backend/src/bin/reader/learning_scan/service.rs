//! Offline worker provisioning only. Use a dedicated NOINHERIT login
//! that can SET ROLE service_role, never an HTTP reader or writer login.
use std::io::{self, Write};

pub(crate) fn service_views(out: &mut impl Write, login: &str) -> io::Result<()> {
    if login.is_empty()
        || login.len() > 63
        || !login.starts_with(|c: char| c.is_ascii_lowercase())
        || !login
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || matches!(
            login,
            "anon"
                | "postgres"
                | "supabase_admin"
                | "authenticated"
                | "authenticator"
                | "service_role"
        )
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid learning worker login",
        ));
    }
    // The verified files service supplies no user ID. Obtain the uploader
    // only for this installation and immutable document/version pair.
    writeln!(out,"create or replace view private.scan_worker_uploader with (security_barrier=true) as
 select v.uploaded_by actor from private.installation_identity i cross join public.document_versions v
 join public.documents d on d.id=v.document_id
 where session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and i.singleton and i.installation_id=nullif(current_setting('luminovia.scan_installation',true),'')::uuid
 and v.document_id=nullif(current_setting('luminovia.scan_doc',true),'')::uuid
 and v.id=nullif(current_setting('luminovia.scan_version',true),'')::uuid
 and d.kind in ('material','chat','participant_submission','portfolio_evidence','h5p_package','scorm_package','invoice','expense_receipt');
 revoke all on private.scan_worker_uploader from public,anon,authenticated,service_role;
 grant select on private.scan_worker_uploader to service_role;")?;
    // Keep lease release possible after membership revocation or expiry.
    let scope = format!(
        r#"select d.id document_id,v.id version_id,v.uploaded_by actor,d.kind,i.installation_id,i.edition,
 coalesce(a.run_id,h.run_id,s.run_id,t.run_id) run_id,a.room_id,a.session_id,a.purpose,a.release_commit,t.assignment_id,t.is_exam,
 coalesce(a.expected_sha256,p.expected_sha256,h.expected_sha256,s.expected_sha256,t.expected_sha256) expected_sha256,
 nullif(current_setting('luminovia.scan_lease',true),'')::uuid lease,
 current_setting('luminovia.scan_state',true) outcome,nullif(current_setting('luminovia.scan_hash',true),'') digest,
 nullif(current_setting('luminovia.scan_scanner',true),'') scanner
 from private.installation_identity i cross join public.documents d join public.document_versions v on v.document_id=d.id
 left join private.academy_course_material_intake a on a.version_id=v.id
 left join private.learning_portfolio_uploads p on p.version_id=v.id and d.kind='portfolio_evidence'
 left join private.course_h5p_packages h on h.version_id=v.id and d.kind='h5p_package'
 left join private.course_scorm_packages s on s.version_id=v.id and d.kind='scorm_package'
 left join private.course_submissions t on t.version_id=v.id
 where session_user='{login}'::name and current_user='service_role' and current_setting('role',true)='service_role'
 and i.singleton and i.installation_id::text=current_setting('luminovia.scan_installation',true)
 and v.uploaded_by::text=current_setting('luminovia.scan_actor',true)
 and d.id::text=current_setting('luminovia.scan_doc',true) and v.id::text=current_setting('luminovia.scan_version',true)
 and d.owner_id=v.uploaded_by and d.uploaded_by=v.uploaded_by and v.version=1
 and case current_setting('luminovia.scan_scope',true)
 when 'academy' then a.version_id is not null and t.version_id is null and
 case when a.purpose='course_chat' then d.scope='room' and d.kind='chat' and d.message_only and d.room_id=a.room_id else d.scope='personal' and d.kind='material' end
 when 'submission' then d.kind='participant_submission' and t.version_id is not null and a.version_id is null and d.scope='personal'
 when 'learning' then d.scope='personal' and a.version_id is null and t.version_id is null and (p.version_id is not null or h.version_id is not null or s.version_id is not null)
 else false end"#
    );
    for (name, query) in [
        ("scope", scope.as_str()),
        ("facts", FACTS),
        ("window_versions", WINDOW_VERSIONS),
        ("window", WINDOW),
        ("paper_versions", PAPER_VERSIONS),
        ("authorized", AUTHORIZED),
    ] {
        writeln!(out,"create or replace view private.learning_worker_{name} with (security_barrier=true) as {query};
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant select on private.learning_worker_{name} to service_role;")?;
    }
    for (name, fields, table, restriction, permissions) in DEFINITIONS {
        writeln!(
            out,
            "create or replace view private.learning_worker_{name} with (security_barrier=true) as
 select {fields} from {table} where {restriction} with local check option;
 revoke all on private.learning_worker_{name} from public,anon,authenticated,service_role;
 grant {permissions} on private.learning_worker_{name} to service_role;"
        )?;
    }
    super::super::file_worker::version_guards(
        out,
        "learning_worker_version",
        "learning_worker_version_guards",
    )
}

const FACTS: &str = r#"select w.*,r.organisation_id,
 exists(select from public.user_roles u join public.role_permissions p using(role) where u.user_id=w.actor and p.permission='courses.manage'
 and u.role in ('owner','admin','management','lecturer','senior_lecturer','client')) manager,
 exists(select from public.user_roles u join public.client_organisation_memberships c on c.user_id=u.user_id
 where u.user_id=w.actor and u.role='client' and c.organisation_id=r.organisation_id and c.removed_at is null) client,
 exists(select from public.user_roles u where u.user_id=w.actor and u.role in ('management','lecturer','senior_lecturer')) mixed,
 exists(select from public.user_roles u where u.user_id=w.actor and u.role in ('lecturer','senior_lecturer'))
 and not exists(select from private.company_lecturer_blocks b where b.lecturer_id=w.actor and b.organisation_id=r.organisation_id and b.blocked)
 and exists(select from public.job_claims c join public.jobs j on j.id=c.job_id where c.lecturer_id=w.actor and j.course_run_id=w.run_id and c.status='confirmed'
 and (w.edition='internal' or exists(select from private.academy_course_instructors x where x.claim_id=c.id and x.course_id=w.run_id and x.instructor_id=w.actor and x.released_at is null))) teacher,
 exists(select from public.user_roles u join private.company_participant_memberships m on m.user_id=u.user_id
 join public.course_enrolments e on e.user_id=u.user_id and e.course_run_id=w.run_id where u.user_id=w.actor and u.role='participant'
 and m.organisation_id=r.organisation_id and m.status='active' and e.status in ('enrolled','completed') and (w.kind='chat' or e.status='enrolled')) learner,
 user_account.email_confirmed_at is not null verified,
 case when w.edition='internal' then exists(select from private.company_premium_settings p where p.organisation_id=r.organisation_id and p.enabled and p.activation)
 else coalesce(l.terms->'modules'='["lms"]'::jsonb,false) end premium
 from private.learning_worker_scope w join public.profiles p on p.id=w.actor and p.active join auth.users user_account on user_account.id=w.actor
 left join public.course_runs r on r.id=w.run_id left join public.organisations o on o.id=r.organisation_id
 left join private.installation_verified_licence l on l.installation_id=w.installation_id
 left join private.academy_course_access a on a.installation_id=w.installation_id
 where w.expected_sha256 is not null and not exists(select from private.account_password_setup pw where pw.user_id=w.actor)
 and (w.kind='portfolio_evidence' or (o.id is not null and r.archived_at is null and o.archived_at is null))
 and (case when w.edition='internal' then w.purpose is null and (w.kind='portfolio_evidence' or exists(select from private.platform_lms_settings s where s.singleton and s.enabled))
 else l.starts_at<=statement_timestamp() and statement_timestamp()<l.expires_at and l.terms->>'release_commit'=a.release_commit
 and (w.purpose is null or w.release_commit=a.release_commit) end)
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=w.document_id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id=w.actor) or (op.kind='chat_room' and op.target_id=w.room_id))))
 and not exists(select from public.document_versions v join private.deletion_storage_fences f on f.path=v.object_path
 where v.document_id=w.document_id and f.bucket in ('portal-clean','portal-quarantine'))"#;

// Stream only version identifiers. Reviews stay tied to their own attempt.
// Unrelated learners, draft feedback and document contents are excluded.
const WINDOW_VERSIONS: &str = r#"with target as (
 select w.actor,w.run_id,w.assignment_id,w.is_exam,g.id team
 from private.learning_worker_facts w
 left join private.course_assignment_team_members m on m.assignment_id=w.assignment_id and m.user_id=w.actor
 left join private.course_assignment_teams g on g.id=m.team_id
 where w.kind='participant_submission' and w.premium and w.verified and w.learner
 and exists(select from private.course_submissions t where t.version_id=w.version_id and t.withdrawn_at is null)
)
select 'extension'::text as kind,x.version as revision,null::uuid as attempt_id,null::integer as review
 from target w join private.course_assignment_extensions x on x.assignment_id=w.assignment_id and x.user_id=w.actor
union all
select 'attempt',t.attempt_no,t.id,r.version from target w
 join private.course_assignment_attempts t on t.assignment_id=w.assignment_id and
 (t.team_id=w.team or (w.team is null and t.team_id is null and t.user_id=w.actor))
 left join private.course_assignment_reviews r on r.attempt_id=t.id and r.state<>'draft'
union all
select 'allowance',x.revision,null,null from target w
 join private.course_exam_time_revisions x on x.run_id=w.run_id and x.participant_id=w.actor
 where w.is_exam and w.assignment_id is null"#;

// Bind raw versions to the requesting learner and immutable upload. No
// file names, storage keys, grading notes, or other learners are projected.
const WINDOW: &str = r#"select w.actor,w.run_id,w.version_id,w.assignment_id,w.is_exam,
 d.version assignment_version,d.due_at base_due,d.max_attempts base_limit,
 g.id team,g.due_at team_due,g.max_attempts team_limit,
 ext.version extension_version,ext.due_at extension,attempt.id attempt_id,attempt.attempt_no,
 review.version review_version,review.state review_state,
 e.version exam_version,e.starts_at,e.ends_at,e.published_at,settings.required,
 allowance.revision allowance_revision,allowance.extra_minutes,
 exists(select from private.course_exam_results x where x.run_id=e.run_id and x.participant_id=w.actor and x.submitted_at is not null) submitted,
 general.enabled
 from private.learning_worker_facts w
 left join private.course_assignments a on a.id=w.assignment_id and a.run_id=w.run_id
 left join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=a.published_version
 left join private.course_assignment_team_members m on m.assignment_id=a.id and m.user_id=w.actor
 left join private.course_assignment_teams g on g.id=m.team_id
 left join private.course_assignment_extensions ext on ext.assignment_id=a.id and ext.user_id=w.actor
 and ext.version=nullif(current_setting('luminovia.scan_extension',true),'')::integer
 left join private.course_assignment_attempts attempt on attempt.assignment_id=a.id and
 (attempt.team_id=g.id or (g.id is null and attempt.team_id is null and attempt.user_id=w.actor))
 and attempt.id=nullif(current_setting('luminovia.scan_attempt',true),'')::uuid
 left join private.course_assignment_reviews review on review.attempt_id=attempt.id and review.state<>'draft'
 and review.version=nullif(current_setting('luminovia.scan_review',true),'')::integer
 left join private.course_timed_exams e on e.run_id=w.run_id and w.is_exam and w.assignment_id is null
 left join private.course_exam_settings settings on settings.run_id=e.run_id
 left join private.course_exam_time_revisions allowance on allowance.run_id=e.run_id and allowance.participant_id=w.actor
 and allowance.revision=nullif(current_setting('luminovia.scan_allowance',true),'')::integer
 left join private.course_submission_settings general on general.run_id=w.run_id and not w.is_exam and w.assignment_id is null
 where w.kind='participant_submission' and w.premium and w.verified and w.learner
 -- Rust selects the versions. Every later use rejects stale or missing keys
 -- even when the changed fact was absent during the initial read.
 and ext.version is not distinct from nullif(current_setting('luminovia.scan_extension',true),'')::integer
 and attempt.id is not distinct from nullif(current_setting('luminovia.scan_attempt',true),'')::uuid
 and review.version is not distinct from nullif(current_setting('luminovia.scan_review',true),'')::integer
 and allowance.revision is not distinct from nullif(current_setting('luminovia.scan_allowance',true),'')::integer
 and not exists(select from private.course_assignment_extensions x
 where x.assignment_id=a.id and x.user_id=w.actor and (ext.version is null or x.version>ext.version))
 and not exists(select from private.course_assignment_attempts x where x.assignment_id=a.id
 and (x.team_id=g.id or (g.id is null and x.team_id is null and x.user_id=w.actor))
 and (attempt.id is null or (x.attempt_no,x.id)>(attempt.attempt_no,attempt.id)))
 and not exists(select from private.course_assignment_reviews x where x.attempt_id=attempt.id and x.state<>'draft'
 and (review.version is null or x.version>review.version))
 and not exists(select from private.course_exam_time_revisions x where x.run_id=e.run_id and x.participant_id=w.actor
 and (allowance.revision is null or x.revision>allowance.revision))
 and exists(select from private.course_submissions t where t.version_id=w.version_id and t.withdrawn_at is null)"#;

// Only the current learner's submission window may expose candidate keys.
// Keep withdrawn versions for supersession. Fences exclude entire documents.
const PAPER_VERSIONS: &str = concat!(
    paper_rows!("(select run_id id from private.learning_worker_window where is_exam and assignment_id is null)", "x.id paper_id,"),
    " and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id) or (op.kind='account' and op.status<>'completed' and op.target_id in(d.owner_id,d.uploaded_by)))
 and not exists(select from public.document_versions stored join private.deletion_storage_fences f on f.path=stored.object_path where stored.document_id=d.id and f.bucket in ('portal-clean','portal-quarantine'))"
);

const AUTHORIZED: &str = r#"select w.* from private.learning_worker_facts w where
 case w.kind
 when 'portfolio_evidence' then w.verified and (exists(select from public.user_roles u where u.user_id=w.actor and u.role in ('owner','admin','management','lecturer','senior_lecturer','client'))
 or (exists(select from public.user_roles u where u.user_id=w.actor and u.role='participant') and not exists(select from public.user_roles u where u.user_id=w.actor and u.role<>'participant')))
 when 'h5p_package' then (w.manager or w.teacher) and exists(select from private.course_h5p_packages x where x.version_id=w.version_id and x.withdrawn_at is null)
 when 'scorm_package' then (w.manager or w.teacher) and exists(select from private.course_scorm_packages x where x.version_id=w.version_id and x.withdrawn_at is null)
 when 'chat' then w.premium and (w.manager or w.teacher or (w.verified and w.learner))
 and exists(select from public.chat_rooms r join public.chat_members m on m.room_id=r.id where r.id=w.room_id and r.course_run_id=w.run_id and r.kind='participant_course' and m.user_id=w.actor and m.removed_at is null)
 when 'material' then case when w.purpose='material' then w.manager or w.teacher or w.client
 else w.premium and (w.manager or w.teacher or (w.purpose<>'exam_staff' and w.client and not w.mixed))
 and case when w.purpose='attendance_evidence' then exists(select from public.course_sessions s where s.id=w.session_id and s.course_run_id=w.run_id)
 else w.purpose in ('student_exam','exam_staff') and exists(select from private.course_exam_settings e where e.run_id=w.run_id and e.required) end end
 when 'participant_submission' then exists(select from private.learning_worker_window win
 where win.version_id=w.version_id and win.actor=w.actor and win.run_id=w.run_id
 and win::text=current_setting('luminovia.scan_window_key',true)
 and clock_timestamp()>=nullif(current_setting('luminovia.scan_opens',true),'')::timestamptz
 and clock_timestamp()<nullif(current_setting('luminovia.scan_closes',true),'')::timestamptz)
 and (w.assignment_id is not null or not w.is_exam or exists(select from private.course_exam_documents p join public.document_versions v on v.id=p.version_id join public.documents d on d.id=v.document_id
 where p.id=nullif(current_setting('luminovia.scan_paper',true),'')::uuid and v.mime_type='application/pdf'
 and p.run_id=w.run_id and p.audience='students' and p.removed_at is null and v.status='clean' and v.sha256 is not null and d.deleted_at is null
 and not exists(select from public.document_versions later join private.course_exam_documents newer on newer.version_id=later.id where later.document_id=d.id and later.version>v.version and newer.run_id=w.run_id and newer.audience='students')
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id) or (op.kind='account' and op.status<>'completed' and op.target_id in(d.owner_id,d.uploaded_by)))
 and not exists(select from public.document_versions stored join private.deletion_storage_fences f on f.path=stored.object_path where stored.document_id=d.id and f.bucket in ('portal-clean','portal-quarantine'))))
 else false end"#;

type Definition = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);
const DEFINITIONS:&[Definition]=&[
("installation","singleton","private.installation_identity","installation_id in(select installation_id from private.learning_worker_scope)","select,update(singleton)"),
("platform","singleton","private.platform_lms_settings","singleton and exists(select from private.learning_worker_scope where edition='internal' and run_id is not null)","select,update(singleton)"),
("identity","id","auth.users","id in(select actor from private.learning_worker_scope)","select,update(id)"),
("profile","id","public.profiles","id in(select actor from private.learning_worker_scope)","select,update(id)"),
("roles","user_id,role","public.user_roles","user_id in(select actor from private.learning_worker_scope)","select,update(user_id)"),
("course","id","public.course_runs","id in(select run_id from private.learning_worker_scope)","select,update(id)"),
("company","id","public.organisations","id in(select r.organisation_id from private.learning_worker_scope w join public.course_runs r on r.id=w.run_id)","select,update(id)"),
("premium","organisation_id","private.company_premium_settings","organisation_id in(select r.organisation_id from private.learning_worker_scope w join public.course_runs r on r.id=w.run_id where w.edition='internal')","select,update(organisation_id)"),
("client","user_id","public.client_organisation_memberships","exists(select from private.learning_worker_facts w where w.actor=user_id and w.organisation_id=client_organisation_memberships.organisation_id)","select,update(user_id)"),
("participant","user_id","private.company_participant_memberships","exists(select from private.learning_worker_facts w where w.actor=user_id and w.organisation_id=company_participant_memberships.organisation_id)","select,update(user_id)"),
("enrolment","user_id","public.course_enrolments","exists(select from private.learning_worker_scope where actor=user_id and run_id=course_run_id)","select,update(user_id)"),
("room","id","public.chat_rooms","id in(select room_id from private.learning_worker_scope)","select,update(id)"),
("member","user_id","public.chat_members","exists(select from private.learning_worker_scope w where w.actor=user_id and w.room_id=chat_members.room_id)","select,update(user_id)"),
("session","id","public.course_sessions","id in(select session_id from private.learning_worker_scope)","select,update(id)"),
("portfolio","version_id","private.learning_portfolio_uploads","version_id in(select version_id from private.learning_worker_scope)","select,update(version_id)"),
("h5p","version_id","private.course_h5p_packages","version_id in(select version_id from private.learning_worker_scope)","select,update(version_id)"),
("scorm","version_id","private.course_scorm_packages","version_id in(select version_id from private.learning_worker_scope)","select,update(version_id)"),
("submission","version_id","private.course_submissions","version_id in(select version_id from private.learning_worker_scope)","select,update(version_id)"),
("academy","version_id","private.academy_course_material_intake","version_id in(select version_id from private.learning_worker_scope)","select,update(version_id)"),
("lease","id,document_id,version_id","private.deletion_upload_leases",
"exists(select from private.learning_worker_scope w where w.document_id=deletion_upload_leases.document_id and w.version_id=deletion_upload_leases.version_id
 and (w.lease=deletion_upload_leases.id or (w.lease is null and w.outcome='scanning' and exists(select from private.learning_worker_authorized a where a.digest=a.expected_sha256))))",
"select,update(id),insert(document_id,version_id),delete"),
("document","id,status","public.documents",
"deleted_at is null and exists(select from private.learning_worker_authorized w where w.document_id=documents.id and w.version_id=documents.current_version_id
 and (w.outcome='scan_error' or w.digest=w.expected_sha256)
 and ((w.lease is null and w.outcome='scanning') or exists(select from private.learning_worker_lease)))","select,update(status)"),
("version","id,status,sha256,scanner_version","public.document_versions",
"exists(select from private.learning_worker_authorized w join private.learning_worker_document d on d.id=w.document_id
 join private.learning_worker_lease l on l.id=w.lease where w.version_id=document_versions.id and w.document_id=document_versions.document_id
 and (document_versions.status in ('scanning','quarantined','scan_error') or (document_versions.status=w.outcome and document_versions.sha256=w.digest and document_versions.scanner_version is not null)))",
"select,update(status,sha256,scanner_version)"),
("audit","actor_id,action,resource_id","public.audit_events",
"exists(select from private.learning_worker_authorized w join private.learning_worker_document d on d.id=w.document_id and d.status=w.outcome
 join private.learning_worker_version v on v.id=w.version_id and v.status=w.outcome and v.sha256=w.digest and v.scanner_version=w.scanner
 where w.document_id=audit_events.resource_id and w.actor=audit_events.actor_id and ((w.outcome='clean' and action in('document.format_validated','document.scan_clean'))
 or (w.outcome='rejected' and action='document.scan_rejected')))","insert")
];
