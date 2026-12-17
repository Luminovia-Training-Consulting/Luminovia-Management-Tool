use super::Projection;
// Every document, team, attempt and grade is reached through the current
// actor's run membership. No message bodies or assessment results leave it.
pub(crate) const LEARNING: &[Projection] = &[
    Projection::new(
        "notice_runs",
        r#"select r.id,t.title,s.manager,s.teacher,s.client,s.learner,
 u.email_confirmed_at is not null as verified,i.edition,
 exists(select from public.course_enrolments e where e.course_run_id=r.id and e.user_id=u.id and e.status='enrolled') as enrolled,
 exists(select from private.profile_premium p where p.id=o.id) as premium,
 i.edition<>'internal' and not coalesce(i.licensed_release=i.installed_release and i.modules='["lms"]'::jsonb,false) as standard_only
 from private.delivery_scope s join public.course_runs r on r.id=s.id join public.course_templates t on t.id=r.template_id
 join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 join auth.users u on u.id=auth.uid() cross join private.reader_installation i
 where (s.manager or s.teacher or s.client or s.learner)
 and (i.edition<>'internal' or i.enabled)
 and not exists(select from private.reader_fenced_runs f where f.id=r.id)"#,
    ),
    Projection::new(
        "notice_chats",
        r#"select n.id,m.room_id,room.title,r.id as run_id,r.title as course,r.premium,r.standard_only,
 r.learner,r.verified,r.teacher,r.manager,a.edition,a.participant
 from private.notice_items n join public.messages m on m.id=n.resource_id and m.deleted_at is null
 join public.chat_rooms room on room.id=m.room_id join public.chat_members member on member.room_id=room.id
 and member.user_id=auth.uid() and member.removed_at is null cross join private.notice_actor a
 left join private.notice_runs r on r.id=room.course_run_id and room.kind='participant_course'
 where n.kind='chat_message' and (
 (a.edition='internal' and not a.participant and exists(select from private.reader_task_rooms t where t.id=room.id))
 or (r.id is not null and ((a.edition='internal' and a.participant and r.learner and r.premium)
 or (a.edition<>'internal' and not r.standard_only and (r.manager or r.teacher or (r.learner and r.verified))))))"#,
    ),
    Projection::new(
        "notice_assignments",
        r#"select a.id,a.run_id,d.title from private.course_assignments a
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=a.published_version
 join private.notice_runs r on r.id=a.run_id and r.learner"#,
    ),
    Projection::new(
        "notice_feedback",
        r#"select t.id,a.id as assignment_id,a.run_id from private.course_assignment_attempts t
 join private.notice_assignments a on a.id=t.assignment_id where
 ((t.team_id is null and t.user_id=auth.uid()) or exists(select from private.course_assignment_team_members m
 where m.team_id=t.team_id and m.assignment_id=a.id and m.user_id=auth.uid()))
 and exists(select from private.course_assignment_reviews review where review.attempt_id=t.id and review.state<>'draft')"#,
    ),
    Projection::new(
        "notice_grade_releases",
        r#"select r.id,
 exists(select from private.course_weighted_releases w where w.run_id=r.id and w.user_id=auth.uid()) as weighted,
 g.exam_revision as revision,g.released_at,g.revision as review_revision
 from private.notice_runs r left join private.course_text_exam_reviews g on g.run_id=r.id
 and g.learner_id=auth.uid() and g.released_at is not null where r.learner"#,
    ),
    built_view!("notice_course_files", notice_course_files()),
    Projection::new(
        "notice_course_events",
        r#"select 'attendance' as source,s.id,s.course_run_id as run_id,null::uuid as related,null::boolean as flag,null::text as title
 from public.course_sessions s join private.course_attendance a on a.session_id=s.id and a.user_id=auth.uid()
 union all select 'completion',id,run_id,null,revoked_at is null,null from private.course_completion_records where user_id=auth.uid()
 union all select 'quiz',q.run_id,q.run_id,null,null,null from private.course_quizzes q join private.course_quiz_versions v
 on v.run_id=q.run_id and v.version=q.version and v.published
 union all select 'preparation',id,run_id,null,client_visible,null from private.course_preparation_items
 union all select 'question',id,run_id,null,author_id=auth.uid(),null from private.course_questions
 union all select 'assignment',id,run_id,null,null,title from private.notice_assignments
 union all select 'feedback',id,run_id,assignment_id,null,null from private.notice_feedback
 union all select 'file',id,run_id,null,category='material',null from private.notice_course_files"#,
    ),
    Projection::new(
        "notice_run_events",
        r#"select e.* from private.notice_course_events e join private.notice_runs r on r.id=e.run_id
 where exists(select from private.notice_items n where n.resource_id=e.id)"#,
    ),
    Projection::new(
        "notice_start",
        r#"select n.id,t.title,r.id as run_id from private.notice_items n
 join private.course_start_alerts a on a.id=n.resource_id and a.stage=n.kind
 join public.course_runs r on r.id=a.course_run_id and r.archived_at is null
 join public.course_templates t on t.id=r.template_id where exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
];

fn notice_course_files() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query};
    let audience = Expr::col(("r", "manager"))
        .or(Expr::col(("r", "teacher")))
        .or(Expr::col(("f", "audience")).eq("all"))
        .or(Expr::col(("r", "client")).and(Expr::col(("f", "audience")).eq("client")))
        .or(Expr::col(("r", "learner")).and(Expr::col(("f", "audience")).eq("participants")));
    let attendance = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_attendance_evidence"), "e")
        .and_where(
            Expr::col(("e", "version_id"))
                .equals(("v", "id"))
                .or(Expr::col(("e", "resource_id")).equals(("f", "id"))),
        )
        .take();
    let deleting = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("op", "status")).ne("completed").and(
                    Expr::col(("op", "target_id")).is_in(
                        [
                            ("d", "owner_id"),
                            ("d", "uploaded_by"),
                            ("d", "job_id"),
                            ("d", "room_id"),
                            ("f", "id"),
                        ]
                        .map(Expr::col),
                    ),
                )),
        )
        .take();
    let storage = Query::select()
        .expr(Expr::val(1))
        .from(("private", "deletion_storage_fences"))
        .and_where(Expr::col("path").equals(("v", "object_path")))
        .and_where(Expr::col("bucket").is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Query::select()
        .columns([
            ("f", "id"),
            ("f", "run_id"),
            ("f", "audience"),
            ("f", "category"),
        ])
        .from_as(("private", "course_resources"), "f")
        .join_as(
            InnerJoin,
            ("private", "notice_runs"),
            "r",
            Expr::col(("r", "id")).equals(("f", "run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("f", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "kind")).eq("material"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .and_where(Expr::col(("f", "removed_at")).is_null())
        .and_where(audience)
        .and_where(Expr::exists(attendance).not())
        .and_where(crate::outline_dao::outside_exam_and_attendance())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(Expr::exists(deleting).not())
        .and_where(Expr::exists(storage).not())
        .take()
}
