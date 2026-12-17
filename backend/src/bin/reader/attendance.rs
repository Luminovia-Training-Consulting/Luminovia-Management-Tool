//! Each operation sees only its current run, assignments and people. Revision
//! and report scopes are separate from the ability to create a new signature.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn attendance_evidence() -> SelectStatement {
    let mut internal = Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("r", "id")), "resource_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_resources"),
            "r",
            Expr::col(("r", "id"))
                .equals(("e", "resource_id"))
                .and(Expr::col(("r", "run_id")).equals(("t", "run_id")))
                .and(Expr::col(("r", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "id")).equals(("r", "version_id")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(Expr::col(("t", "edition")).eq("internal"))
        .and_where(Expr::col(("t", "premium")))
        .take();
    let external = Query::select()
        .column(("e", "id"))
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "resource_id",
        )
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("e", "attached_at"))
        .from_as(("private", "att_session"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "session_id"))
                .equals(("t", "id"))
                .and(Expr::col(("e", "source")).eq("academy_scan")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "academy_course_material_intake"),
            "x",
            Expr::col(("x", "run_id"))
                .equals(("t", "run_id"))
                .and(Expr::col(("x", "session_id")).equals(("e", "session_id")))
                .and(Expr::col(("x", "version_id")).equals(("e", "version_id")))
                .and(Expr::col(("x", "purpose")).eq("attendance_evidence")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "version")).eq(1)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("t", "route")).eq("/rpc/course_session_register"))
        .and_where(
            Expr::col(("t", "edition"))
                .ne("internal")
                .or(Expr::col(("t", "premium")).not()),
        )
        .and_where(crate::file_receipts::accepted(Expr::col(("t", "edition"))))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .take();
    internal.union(UnionType::All, external).take()
}
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "att_keys",
        r#"select a.id,i.edition,i.enabled,
 nullif(current_setting('luminovia.att_run',true),'')::uuid run_key,
 nullif(current_setting('luminovia.att_session',true),'')::uuid session_key,
 nullif(current_setting('luminovia.att_user',true),'')::uuid user_key,
 current_setting('request.path',true) route,
 exists(select from private.reader_grants where permission='courses.manage') manager,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 exists(select from private.reader_roles where role='admin') admin
 from private.reader_identity a cross join private.reader_installation i where a.operational"#,
    ),
    Projection::new(
        "att_lesson_actor",
        r#"select a.id,
 a.teacher and x.scope in ('own','detail') as own,
 a.manager and x.scope in ('management','detail') as management,
 x.scope in ('customer','detail') as customer
 from private.att_keys a cross join lateral (select current_setting('luminovia.att_lesson_scope',true) scope) x
 where a.edition='internal' and a.enabled and
 ((a.route='/rpc/course_lesson_log_detail' and x.scope='detail') or
 (a.route='/rpc/course_lesson_log_list' and ((x.scope='own' and a.teacher) or (x.scope='management' and a.manager)
 or (x.scope='customer' and exists(select from private.reader_roles where role='client')))))"#,
    ),
    // signable is the actor/claim eligibility bit. Rust applies the end
    // instant. The insert view still independently rejects early signatures.
    Projection::new(
        "att_lesson_scope_rows",
        r#"select s.id,r.id course_run_id,r.organisation_id,j.title,p.display_name lecturer_name,s.starts_at,s.ends_at,j.time_zone,
 a.own and c.lecturer_id=a.id own,a.management,
 a.customer and exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id) customer,
 a.own and c.lecturer_id=a.id and c.status='confirmed' and s.released_at is null
 and r.archived_at is null and not exists(select from private.company_lecturer_blocks b
 where b.organisation_id=r.organisation_id and b.lecturer_id=c.lecturer_id and b.blocked) signable
 from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id
 join public.jobs j on j.id=c.job_id join public.course_runs r on r.id=j.course_run_id
 join public.profiles p on p.id=c.lecturer_id cross join private.att_lesson_actor a
 where (a.own and c.lecturer_id=a.id) or a.management or
 (a.customer and exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id))"#,
    ),
    Projection::new(
        "att_lesson_versions",
        r#"select v.session_id,v.revision,v.lecturer_name,v.scheduled_start,v.scheduled_end,v.time_zone,v.topic,v.description,v.signed_at
 from private.att_lesson_scope_rows s join private.course_lesson_log_versions v on v.session_id=s.id and v.course_run_id=s.course_run_id
 where (s.own and v.lecturer_id=auth.uid()) or s.management or (s.customer and v.organisation_id=s.organisation_id)"#,
    ),
    Projection::new(
        "att_sign_scope",
        r#"select s.id,s.claim_id,r.id course_run_id,r.organisation_id,s.starts_at,s.ends_at,j.time_zone,
 exists(select from private.company_lecturer_blocks b where b.organisation_id=r.organisation_id and b.lecturer_id=a.id and b.blocked) blocked
 from private.att_keys a join public.assignment_sessions s on s.id=a.session_key and s.released_at is null
 join public.job_claims c on c.id=s.claim_id and c.lecturer_id=a.id and c.status='confirmed'
 join public.jobs j on j.id=c.job_id join public.course_runs r on r.id=j.course_run_id and r.archived_at is null
 where a.edition='internal' and a.enabled and a.teacher and a.route='/rpc/sign_course_lesson_log'"#,
    ),
    Projection::new(
        "att_revision_numbers",
        "select v.session_id,v.revision from private.course_lesson_log_versions v
 join private.att_lesson_scope_rows s on s.id=v.session_id where s.signable
 union all select v.session_id,v.revision from private.course_lesson_log_versions v
 join private.att_sign_scope s on s.id=v.session_id",
    ),
    Projection::new(
        "att_sign_versions",
        r#"select v.session_id,v.course_run_id,v.organisation_id,v.revision,v.lecturer_name,v.scheduled_start,v.scheduled_end,v.time_zone,v.topic,v.description,v.signed_at,v.request_id
 from private.course_lesson_log_versions v where v.lecturer_id=auth.uid() and exists(select from private.att_sign_scope)"#,
    ),
    Projection::new(
        "att_scope",
        r#"select s.id,s.organisation_id,s.manager,s.client,s.teacher,r.time_zone,k.edition,k.route,k.session_key,k.user_key,
 exists(select from private.profile_premium p where p.id=o.id) premium,
 k.edition<>'internal' and not exists(select from private.reader_installation i where i.modules='["lms"]'::jsonb
 and i.licensed_release=i.installed_release) standard_only
 from private.delivery_scope s join private.att_keys k on k.run_key=s.id
 join public.course_runs r on r.id=s.id join public.organisations o on o.id=s.organisation_id and o.archived_at is null
 where (s.manager or s.teacher or s.client) and (k.edition<>'internal' or k.enabled)
 and k.route in ('/rpc/course_attendance_summary','/rpc/course_session_register','/rpc/save_course_session_attendance','/rpc/import_course_session_attendance')
 and not exists(select from private.reader_fenced_runs f where f.id=s.id)"#,
    ),
    Projection::new(
        "att_class",
        r#"select s.id,c.id class_id,c.organisation_id,
 case when exists(select from private.reader_customer_runs x where x.id=s.id) then c.name end class_name
 from private.att_scope s join private.course_class_assignments a on a.course_id=s.id and a.organisation_id=s.organisation_id
 join private.course_classes c on c.id=a.class_id and c.organisation_id=a.organisation_id
 where s.route='/rpc/course_attendance_summary'
 and ((s.edition='internal' and s.premium) or (s.edition<>'internal' and not s.standard_only))"#,
    ),
    Projection::new(
        "att_runs",
        r#"select id,organisation_id,manager from private.att_scope
 where route<>'/rpc/course_attendance_summary' or (edition='internal' and premium) or (edition<>'internal' and not standard_only)
 union select r.id,r.organisation_id,s.manager from private.att_scope s join private.att_class c on c.id=s.id
 join private.course_class_assignments a on a.class_id=c.class_id and a.organisation_id=c.organisation_id
 join private.delivery_scope r on r.id=a.course_id and r.organisation_id=a.organisation_id
 where (s.manager or s.client or r.teacher) and not exists(select from private.reader_fenced_runs f where f.id=r.id)"#,
    ),
    Projection::new(
        "att_members",
        r#"select r.id run_id,p.id user_id,p.display_name name
 from private.att_runs r join public.course_enrolments e on e.course_run_id=r.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id where r.manager or (p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=r.organisation_id and m.status='active'))"#,
    ),
    Projection::new(
        "att_session",
        r#"select t.id,t.starts_at,t.ends_at,s.* from
 (select id as run_id,session_key,manager,teacher,organisation_id,edition,time_zone,route,premium,user_key from private.att_scope) s
 join public.course_sessions t on t.id=s.session_key and t.course_run_id=s.run_id"#,
    ),
    Projection::new(
        "att_marks",
        r#"select t.id session_id,t.starts_at,t.ends_at,m.run_id,m.user_id,a.state,a.register_status,a.minutes,a.arrival_at,a.departure_at,a.staff_note,a.version
 from private.att_members m join public.course_sessions t on t.course_run_id=m.run_id
 join private.course_attendance a on a.session_id=t.id and a.user_id=m.user_id
 join private.att_keys k on k.route='/rpc/course_attendance_summary' or k.session_key=t.id"#,
    ),
    Projection::new(
        "att_audit",
        r#"select a.id,a.user_id,a.actor_id,a.old_state,a.new_state,a.reason,a.created_at
 from private.course_attendance_audit a join private.att_session t on t.id=a.session_id
 where t.route='/rpc/course_session_register' and (t.manager or t.teacher or t.edition<>'internal')
 and (t.manager or exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=t.organisation_id and m.status='active'
 where p.id=a.user_id and p.active))"#,
    ),
    built_view!("att_evidence", attendance_evidence()),
    Projection::new(
        "att_completions",
        r#"select r.user_id from private.course_completion_records r
 join private.att_session s on s.run_id=r.run_id and s.user_key=r.user_id where r.revoked_at is null
 and exists(select from private.att_members m where m.run_id=r.run_id and m.user_id=r.user_id)"#,
    ),
    Projection::new(
        "att_retained",
        r#"select r.id,r.organisation_id,r.time_zone from public.course_runs r join private.att_keys k on k.run_key=r.id
 where k.route='/rpc/inspect_retained_course_attendance' and k.admin and k.edition='internal' and k.enabled
 and not exists(select from private.profile_premium p where p.id=r.organisation_id)"#,
    ),
    Projection::new(
        "att_retained_marks",
        r#"select t.id session_id,t.starts_at,t.ends_at,a.user_id,p.display_name name,a.state,a.register_status,a.arrival_at,a.departure_at,a.staff_note note
 from private.att_retained r join public.course_sessions t on t.course_run_id=r.id join private.course_attendance a on a.session_id=t.id
 join public.profiles p on p.id=a.user_id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("att_lock_","exists(select from private.att_keys where route in ('/rpc/sign_course_lesson_log','/rpc/save_course_session_attendance','/rpc/import_course_session_attendance','/rpc/inspect_retained_course_attendance','/rpc/confirm_course_sessions'))",&[
 ("actor","id,display_name","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("events","actor_id,action,resource_id,details","public.audit_events",r#"actor_id=auth.uid() and exists(select from private.att_keys k where
 (k.route='/rpc/sign_course_lesson_log' and k.teacher and resource_id=k.session_key and action='course_lesson_log.signed')
 or (k.route='/rpc/import_course_session_attendance' and resource_id=k.session_key and action='course.attendance_imported')
 or (k.route='/rpc/inspect_retained_course_attendance' and k.admin and resource_id=k.run_key and action='course.retained_attendance_inspected')
 or (k.route='/rpc/confirm_course_sessions' and k.manager and resource_id=k.run_key and action='course.preparation.sessions_confirmed'))"#,"insert")
 ])?;
    c.install("att_ready_","exists(select from private.att_keys where manager and edition='internal' and route='/rpc/confirm_course_sessions')",&[
 ("run","id","public.course_runs","id=(select run_key from private.att_keys) and archived_at is null","select,update(id)"),
 ("settings","course_run_id,version,confirmed_schedule,confirmed_staffing,confirmed_by,confirmed_at,updated_at","private.course_readiness_settings","course_run_id=(select run_key from private.att_keys)","select,insert(course_run_id),update(version,confirmed_schedule,confirmed_staffing,confirmed_by,confirmed_at,updated_at)"),
 ("requests","actor_id,request_id,payload,result","private.course_readiness_requests","actor_id=auth.uid()","select,insert"),
 ("events","course_run_id,actor_id,action,details","private.course_readiness_events","course_run_id=(select run_key from private.att_keys) and actor_id=auth.uid() and action='sessions_confirmed'","insert")
 ])?;
    c.install("att_sign_","exists(select from private.att_sign_scope)",&[
 ("claim","id","public.job_claims","id=(select claim_id from private.att_sign_scope) and lecturer_id=auth.uid() and status='confirmed'","select,update(id)"),
 ("session","id","public.assignment_sessions","id=(select id from private.att_sign_scope) and released_at is null","select,update(id)"),
 ("entry","session_id,revision,course_run_id,organisation_id,lecturer_id,lecturer_name,scheduled_start,scheduled_end,time_zone,topic,description,request_id,signed_at","private.course_lesson_log_versions",
 r#"lecturer_id=auth.uid() and exists(select from private.att_sign_scope x where not x.blocked and x.id=session_id
 and x.course_run_id=course_lesson_log_versions.course_run_id and x.organisation_id is not distinct from course_lesson_log_versions.organisation_id
 and x.starts_at=scheduled_start and x.ends_at=scheduled_end and x.ends_at<=statement_timestamp())"#,
 "select,insert(session_id,revision,course_run_id,organisation_id,lecturer_id,lecturer_name,scheduled_start,scheduled_end,time_zone,topic,description,request_id)")
 ])?;
    c.install(
        "att_inspect_",
        "exists(select from private.att_retained)",
        &[
            (
                "run",
                "id,time_zone,organisation_id",
                "public.course_runs",
                "id=(select id from private.att_retained)",
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                "id=(select organisation_id from private.att_retained)",
                "select,update(id)",
            ),
        ],
    )?;
    c.install("att_write_","exists(select from private.att_session where route in ('/rpc/save_course_session_attendance','/rpc/import_course_session_attendance'))",&[
 ("install","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select run_id from private.att_session) and archived_at is null","select,update(id)"),
 ("org","id","public.organisations","id=(select organisation_id from private.att_session) and archived_at is null","select,update(id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.att_session)","select,update(user_id)"),
 ("session","id","public.course_sessions","id=(select id from private.att_session) and course_run_id=(select run_id from private.att_session)","select,update(id)"),
 ("profile","id","public.profiles","id=(select user_key from private.att_session) and active","select,update(id)"),
 ("role","user_id","public.user_roles","user_id=(select user_key from private.att_session) and role='participant'","select,update(user_id)"),
 ("membership","user_id","private.company_participant_memberships","user_id=(select user_key from private.att_session) and organisation_id=(select organisation_id from private.att_session) and status='active'","select,update(user_id)"),
 ("enrolment","user_id","public.course_enrolments","user_id=(select user_key from private.att_session) and course_run_id=(select run_id from private.att_session) and status in ('enrolled','completed')","select,update(user_id)"),
 ("mark","*","private.course_attendance",
 "session_id=(select id from private.att_session) and user_id=(select user_key from private.att_session) and user_id in (select user_id from private.att_members)",
 "select,insert(session_id,user_id,state,minutes,register_status,arrival_at,departure_at,staff_note),update(state,minutes,register_status,arrival_at,departure_at,staff_note,version,updated_at)"),
 ("audit","session_id,user_id,actor_id,old_state,new_state,reason","private.course_attendance_audit",
 "actor_id=auth.uid() and session_id=(select id from private.att_session) and user_id=(select user_key from private.att_session) and user_id in (select user_id from private.att_members)","insert")
 ])
}
