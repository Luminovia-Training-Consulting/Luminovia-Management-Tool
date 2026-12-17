//! Course membership, paper ownership and result visibility are independent.
//! These projections expose no document contents, paths or storage credentials.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "timed_keys",
        r#"select a.id,a.operational,current_setting('request.path',true) route,
 nullif(current_setting('luminovia.timed_user',true),'')::uuid person,
 nullif(current_setting('luminovia.timed_run',true),'')::uuid run_key,
 nullif(current_setting('luminovia.timed_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.timed_paper',true),'')::uuid paper_key
 from private.reader_identity a where a.operational or a.participant"#,
    ),
    Projection::new(
        "timed_scope",
        r#"select c.id,c.organisation_id,c.manager,c.teacher,c.client,c.learner,c.edition='internal' internal,
 c.writable,k.route,k.person,k.version_key,k.paper_key
 from private.learning_file_context c join private.timed_keys k on k.run_key=c.id
 where c.premium and (c.teacher or c.manager or c.client or c.learner)
 and k.route in ('/rpc/course_exam_state','/rpc/set_course_exam_extra_time','/rpc/save_course_exam_schedule',
 '/rpc/save_course_exam_grades','/rpc/import_course_exam_grades','/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf')"#,
    ),
    Projection::new(
        "timed_writer",
        r#"select * from private.timed_scope c where c.writable and
 ((c.route='/rpc/set_course_exam_extra_time' and c.manager)
 or (c.route in ('/rpc/save_course_exam_grades','/rpc/import_course_exam_grades') and (c.manager or c.teacher))
 or (c.route in ('/rpc/save_course_exam_schedule','/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf') and (c.manager or c.teacher or c.client)))"#,
    ),
    Projection::new(
        "timed_results",
        r#"select r.run_id,c.title course,c.organisation_id,t.title,r.score,t.pass_percent,t.published_at
 from private.timed_keys k join private.course_exam_results r on r.participant_id=k.person
 join private.learning_file_context c on c.id=r.run_id and c.premium
 join private.course_timed_exams t on t.run_id=r.run_id and t.published_at is not null
 join private.course_exam_settings s on s.run_id=r.run_id and s.required
 join public.course_enrolments e on e.course_run_id=r.run_id and e.user_id=r.participant_id and e.status in ('enrolled','completed')
 where k.route='/rpc/published_course_exam_results' and r.score is not null and
 (c.manager or c.teacher or (c.learner and r.participant_id=k.id)
 or (c.client and exists(select from public.profiles p join public.user_roles u on u.user_id=p.id and u.role='participant'
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active'
 where p.id=r.participant_id and p.active)))"#,
    ),
    Projection::new(
        "timed_schedule_base",
        r#"select t.title,t.visible_from,t.starts_at,t.ends_at,t.pass_percent,t.version,
 s.required,t.published_at is not null published,c.manager,c.teacher,c.client,c.learner,c.writable,r.submitted_at,
 exists(select from public.course_enrolments e where e.course_run_id=c.id and e.user_id=auth.uid() and e.status='enrolled') enrolled
 from private.timed_scope c join private.course_timed_exams t on t.run_id=c.id
 left join private.course_exam_settings s on s.run_id=c.id
 left join private.course_exam_results r on r.run_id=c.id and r.participant_id=auth.uid()"#,
    ),
    Projection::new(
        "timed_own_versions",
        "select x.revision,x.extra_minutes from private.timed_scope c
 join private.course_exam_time_revisions x on x.run_id=c.id and x.participant_id=auth.uid()
 where c.route='/rpc/course_exam_state'",
    ),
    Projection::new(
        "timed_allowance_versions",
        r#"select x.participant_id,x.revision,x.extra_minutes,c.manager,e.status='enrolled' enrolled
 from private.timed_scope c
 join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join private.course_exam_time_revisions x on x.run_id=c.id and x.participant_id=e.user_id
 where (c.teacher or c.manager) and c.route in
 ('/rpc/course_exam_state','/rpc/save_course_exam_grades','/rpc/import_course_exam_grades')"#,
    ),
    Projection::new(
        "timed_roster_base",
        r#"select e.user_id participant_id,p.display_name name,e.status='enrolled' enrolled,r.submitted_at,r.score,
 case when c.manager or c.teacher then r.submitted_version_id end version_id,
 case when c.manager or c.teacher then v.original_name end file_name,
 case when c.manager or c.teacher then active.eligible end eligible
 from private.timed_scope c join private.course_exam_settings s on s.run_id=c.id and s.required
 join private.course_timed_exams t on t.run_id=c.id
 join public.course_enrolments e on e.course_run_id=c.id and e.status in ('enrolled','completed')
 join public.profiles p on p.id=e.user_id
 left join private.course_exam_results r on r.run_id=c.id and r.participant_id=e.user_id
 left join public.document_versions v on v.id=r.submitted_version_id
 cross join lateral (select p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role='participant')
 and exists(select from private.company_participant_memberships m where m.user_id=p.id and m.organisation_id=c.organisation_id and m.status='active') eligible) active
 where c.manager or c.teacher or (c.client and t.published_at is not null and r.score is not null and active.eligible)"#,
    ),
    built_view!(
        "timed_student_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Learner)
    ),
    // A separate storage guard prevents draft metadata from being disclosed
    // outside a live paper. This intermediate has no direct reader grant.
    Projection::new(
        "timed_student_paper",
        r#"select x.id from private.timed_scope c
 join private.course_exam_documents x on x.run_id=c.id and x.audience='students' and x.removed_at is null
 join public.document_versions v on v.id=x.version_id and v.status='clean' and v.sha256 is not null and v.mime_type='application/pdf'
 join public.documents d on d.id=v.document_id and d.deleted_at is null
 where c.learner and c.route='/rpc/course_exam_state' and not exists(select from private.learning_file_fences f where f.id=d.id)
 and not exists(select from public.document_versions next_version join private.course_exam_documents later
 on later.version_id=next_version.id and later.run_id=c.id and later.audience='students'
 where next_version.document_id=d.id and next_version.version>v.version)"#,
    ),
    Projection::new(
        "timed_draft",
        r#"select v.id version_id,v.original_name name,v.created_at
 from private.timed_scope c join private.course_submissions s on s.run_id=c.id and s.is_exam and s.withdrawn_at is null
 join public.document_versions v on v.id=s.version_id and v.uploaded_by=auth.uid() and v.status='clean' and v.sha256=s.expected_sha256
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.owner_id=auth.uid() and d.status='clean' and d.deleted_at is null
 where c.learner and c.route='/rpc/course_exam_state' and not exists(select from private.learning_file_fences f where f.id=d.id)
 and exists(select from private.timed_student_paper)"#,
    ),
    Projection::new(
        "timed_days",
        r#"select r.time_zone,s.starts_at,s.ends_at from private.timed_writer c
 join public.course_runs r on r.id=c.id join public.course_sessions s on s.course_run_id=r.id where c.route='/rpc/save_course_exam_schedule'"#,
    ),
    Projection::new(
        "timed_schedule_evidence",
        r#"select c.id from private.timed_writer c where c.route='/rpc/save_course_exam_schedule'
 and (exists(select from private.course_exam_results r where r.run_id=c.id)
 or exists(select from private.course_submissions s where s.run_id=c.id and s.is_exam and s.withdrawn_at is null))"#,
    ),
    Projection::new(
        "timed_preparation_v2",
        r#"select r.id,s.required,
 exists(select from private.course_text_exam_versions t where t.run_id=r.id) written,
 exists(select from private.course_timed_exams t where t.run_id=r.id) timed
 from private.timed_keys k join public.course_runs r on r.id=k.run_key and r.archived_at is null
 left join private.course_exam_settings s on s.run_id=r.id
 where k.route='/rpc/confirm_course_without_exam' and k.operational and exists(select from private.reader_installation where edition='internal')
 and exists(select from public.course_sessions t where t.course_run_id=r.id and t.ends_at>now())
 and (exists(select from private.reader_grants where permission='courses.manage')
 or (exists(select from public.jobs j join public.job_claims c on c.job_id=j.id and c.lecturer_id=k.id and c.status='confirmed'
 join public.assignment_sessions a on a.claim_id=c.id and a.released_at is null where j.course_run_id=r.id and j.status<>'archived')
 and (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))
 or (exists(select from private.reader_roles where role='admin') and exists(select from private.reader_grants where permission='jobs.manage')))))"#,
    ),
    built_view!(
        "timed_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Preparation)
    ),
    Projection::new(
        "timed_owned_pdf",
        r#"select x.version_id from private.timed_writer c join private.course_exam_documents x
 on x.id=c.paper_key and x.run_id=c.id and x.removed_at is null and x.created_by=auth.uid()
 join public.document_versions v on v.id=x.version_id join public.documents d on d.id=v.document_id and d.owner_id=auth.uid()
 where not c.internal and c.route='/rpc/remove_course_exam_pdf' and (c.manager or c.teacher
 or (x.audience='students' and c.client and not exists(select from private.reader_roles where role in ('management','lecturer','senior_lecturer'))))"#,
    ),
    // The installer appends the optional website attachment registry exclusion.
    built_view!("timed_exam_source", timed_exam_source()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("timed_lock_","exists(select from private.timed_writer) or exists(select from private.timed_preparation_v2)",&[
 ("install","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select id from private.timed_writer) and archived_at is null","select,update(id)"),
 ("org","id","public.organisations","id=(select organisation_id from private.timed_writer) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.timed_writer) and enabled and activation","select,update(organisation_id)"),
 ("auth","id","auth.users","id=auth.uid()","select,update(id)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","user_id,role","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("client","user_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.timed_writer)","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events",r#"actor_id=auth.uid() and exists(select from private.timed_keys k where
 (resource_id=k.run_key and ((k.route='/rpc/confirm_course_without_exam' and action='course.no_exam_confirmed')
 or (k.route='/rpc/save_course_exam_schedule' and action='course_exam.schedule_saved')
 or (k.route='/rpc/set_course_exam_extra_time' and action='course_exam.time_allowance_revised')
 or (k.route in ('/rpc/save_course_exam_grades','/rpc/import_course_exam_grades') and action='course_exam.grades_saved')
 or (k.route='/rpc/save_course_exam_grades' and action='course_exam.grades_published')))
 or (resource_id=k.paper_key and ((k.route='/rpc/share_course_exam_pdf' and action='course.exam_pdf_shared')
 or (k.route='/rpc/remove_course_exam_pdf' and action='course.exam_pdf_removed'))))"#,"insert")
 ])?;
    c.install(
        "timed_without_",
        "exists(select from private.timed_preparation_v2)",
        &[
            (
                "run",
                "id",
                "public.course_runs",
                "id=(select id from private.timed_preparation_v2) and archived_at is null",
                "select,update(id)",
            ),
            (
                "settings",
                "run_id,version,required,without_exam_version,updated_by,updated_at",
                "private.course_exam_settings",
                "run_id=(select id from private.timed_preparation_v2)",
                "select,insert(run_id),update(version,without_exam_version,updated_by,updated_at)",
            ),
        ],
    )?;
    c.install("timed_schedule_","exists(select from private.timed_writer where route='/rpc/save_course_exam_schedule')",&[
 ("exam","run_id,title,visible_from,starts_at,ends_at,pass_percent,version","private.course_timed_exams","run_id=(select id from private.timed_writer)","select,insert(run_id,title,visible_from,starts_at,ends_at,pass_percent),update(title,visible_from,starts_at,ends_at,pass_percent,version)"),
 ("settings","run_id,required,version,updated_by,updated_at,allow_untimed_papers","private.course_exam_settings","run_id=(select id from private.timed_writer)","select,insert(run_id,required,version,updated_by),update(required,version,updated_by,updated_at,allow_untimed_papers)")
 ])?;
    c.install("timed_extra_","exists(select from private.timed_writer where route='/rpc/set_course_exam_extra_time' and manager)",&[
 ("enrolment","user_id","public.course_enrolments","course_run_id=(select id from private.timed_writer) and user_id=(select person from private.timed_writer) and status='enrolled'","select,update(user_id)"),
 ("exam","run_id,starts_at,published_at","private.course_timed_exams","run_id=(select id from private.timed_writer) and exists(select from private.timed_schedule_base where required)","select,update(run_id)"),
 ("allowances","run_id,participant_id,revision,extra_minutes","private.course_exam_time_revisions","run_id=(select id from private.timed_writer) and participant_id=(select person from private.timed_writer)","select,insert")
 ])?;
    c.install("timed_import_","exists(select from private.timed_writer where route='/rpc/import_course_exam_grades' and (teacher or manager))",&[
 ("profiles","id","public.profiles","id in(select participant_id from private.timed_roster_base) and active","select,update(id)"),
 ("roles","user_id","public.user_roles","user_id in(select participant_id from private.timed_roster_base) and role='participant'","select,update(user_id)"),
 ("members","user_id","private.company_participant_memberships","user_id in(select participant_id from private.timed_roster_base) and organisation_id=(select organisation_id from private.timed_writer) and status='active'","select,update(user_id)"),
 ("enrolments","user_id","public.course_enrolments","course_run_id=(select id from private.timed_writer) and status in ('enrolled','completed')","select,update(user_id)")
 ])?;
    c.install("timed_grade_","exists(select from private.timed_writer where route in ('/rpc/import_course_exam_grades','/rpc/save_course_exam_grades') and (teacher or manager))",&[
 ("results","run_id,participant_id,score","private.course_exam_results","run_id=(select id from private.timed_writer) and participant_id in(select participant_id from private.timed_roster_base)","select,insert,update(score)"),
 ("exam","run_id,version,published_at","private.course_timed_exams","run_id=(select id from private.timed_writer)","select,update(version,published_at)")
 ])?;
    c.install("timed_pdf_","exists(select from private.timed_writer where route in ('/rpc/share_course_exam_pdf','/rpc/remove_course_exam_pdf'))",&[
 ("document","id","public.documents","owner_id=auth.uid() and id in (select v.document_id from public.document_versions v join private.timed_writer c on c.version_key=v.id)","select,update(id)"),
 ("version","id","public.document_versions","id=(select version_key from private.timed_writer) and document_id in (select id from private.timed_pdf_document)","select,update(id)"),
 ("links","id,run_id,version_id,audience,created_by,removed_at","private.course_exam_documents",r#"exists(select from private.timed_writer c where c.id=course_exam_documents.run_id
 and ((c.route='/rpc/share_course_exam_pdf' and c.version_key=course_exam_documents.version_id)
 or (c.route='/rpc/remove_course_exam_pdf' and c.paper_key=course_exam_documents.id and (c.internal or course_exam_documents.created_by=auth.uid()))))"#,
 "select,insert(run_id,version_id,audience,created_by),update(removed_at)")
 ])
}

fn timed_exam_source() -> sea_query::SelectStatement {
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgBinOper};

    let direct = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(filter)
                .take(),
        )
    };
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let run_differs = || Expr::col(("x", "run_id")).ne(Expr::col(("c", "id")));
    let intake_version = || Expr::col(("x", "version_id")).equals(("v", "id"));
    let document_id = || Expr::col(("x", "document_id")).equals(("d", "id"));
    let scanned = Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        );
    let registered = direct("support_attachments", document_id())
        .or(direct("accounting_customer_invoices", document_id()))
        .or(direct("accounting_customer_credit_notes", document_id()));
    let job = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
            .and_where(Expr::col(("j", "course_run_id")).equals(("c", "id")))
            .take(),
    );
    let internal = || Expr::col(("c", "internal"));
    let personal = Expr::col(("d", "scope"))
        .eq("personal")
        .and(Expr::col(("d", "owner_id")).eq(uid()))
        .and(
            internal().or(Expr::col(("d", "uploaded_by"))
                .eq(uid())
                .and(Expr::col(("v", "uploaded_by")).eq(uid()))),
        );
    let job_file = internal()
        .and(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
        .and(job);

    Query::select()
        .column(("s", "required"))
        .expr_as(Expr::col(("s", "allow_untimed_papers")), "untimed")
        .expr_as(
            direct(
                "course_timed_exams",
                Expr::col(("x", "run_id")).equals(("c", "id")),
            ),
            "scheduled",
        )
        .expr_as(scanned, "scanned")
        .expr_as(registered, "registered")
        .expr_as(
            document_link("course_resources", Expr::col(("x", "removed_at")).is_null()),
            "resource",
        )
        .expr_as(
            direct(
                "academy_course_material_intake",
                intake_version().and(
                    run_differs()
                        .or(Expr::col(("x", "purpose"))
                            .is_in(["exam_staff", "attendance_evidence"])),
                ),
            ),
            "other_intake",
        )
        .expr_as(
            document_link("course_exam_documents", run_differs()),
            "other_exam",
        )
        .expr_as(
            direct(
                "academy_course_material_intake",
                intake_version()
                    .and(Expr::col(("x", "run_id")).equals(("c", "id")))
                    .and(Expr::col(("x", "purpose")).eq("exam_staff")),
            ),
            "key_intake",
        )
        .expr_as(
            document_link(
                "academy_course_material_intake",
                Expr::col(("x", "purpose"))
                    .ne("exam_staff")
                    .or(run_differs()),
            )
            .or(document_link(
                "course_exam_documents",
                Expr::col(("x", "audience")).ne("exam_staff"),
            )),
            "key_conflict",
        )
        .expr_as(
            document_link(
                "course_exam_documents",
                Expr::col(("x", "audience")).ne("students"),
            ),
            "student_conflict",
        )
        .from_as(("private", "timed_writer"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "version_key")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "route")).eq("/rpc/share_course_exam_pdf"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(crate::file_receipts::unfenced())
        .and_where(personal.or(job_file))
        .take()
}
