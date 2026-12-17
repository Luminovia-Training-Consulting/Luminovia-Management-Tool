//! Internal discussion and teaching facts. Visibility gates apply before any
//! hidden comment or private document data can leave the database.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "comment_resource_scope",
        r#"with requested as (
 select a.id actor_id,
   exists(select from private.reader_grants where permission='jobs.manage') jobs,
   exists(select from private.reader_grants where permission='courses.manage') courses,
   exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
   case when op.mutation then c.id end comment_id,
   case when op.mutation then case when c.job_id is not null then 'job' else 'template' end
     else current_setting('luminovia.comment_kind',true) end kind,
   case when op.mutation then coalesce(c.job_id,c.template_id)
     else nullif(current_setting('luminovia.comment_resource',true),'')::uuid end resource_id
 from private.reader_identity a cross join private.reader_installation i
 cross join lateral (select current_setting('request.path',true) in ('/rpc/edit_resource_comment','/rpc/moderate_resource_comment','/rpc/withdraw_resource_comment') mutation) op
 left join private.resource_comments c on op.mutation and c.id=nullif(current_setting('luminovia.comment_id',true),'')::uuid
 where a.operational and i.edition='internal' and current_setting('request.path',true) in
 ('/rpc/resource_comments','/rpc/comment_context','/rpc/add_resource_comment','/rpc/edit_resource_comment','/rpc/moderate_resource_comment','/rpc/withdraw_resource_comment')
 )
 select a.actor_id,a.comment_id,a.kind,j.id resource_id,j.status='archived' archived,a.jobs moderator
 from requested a join public.jobs j on a.kind='job' and j.id=a.resource_id
 join private.reader_visible_jobs v on v.id=j.id
 where a.jobs or a.teacher
 union all
 select a.actor_id,a.comment_id,a.kind,t.id,t.archived_at is not null,a.courses
 from requested a join public.course_templates t on a.kind='template' and t.id=a.resource_id
 where a.courses or (a.teacher and (
    t.owner_organisation_id in(select organisation_id from private.reader_lms_clients)
    or (t.owner_organisation_id is null and exists(select from private.reader_lms_clients m
       where exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id=m.organisation_id)
       and not exists(select from public.course_runs r where r.template_id=t.id and r.organisation_id is distinct from m.organisation_id)))
    or exists(select from public.course_runs r join public.jobs j on j.course_run_id=r.id
       join public.job_claims c on c.job_id=j.id and c.lecturer_id=a.actor_id and c.status='confirmed'
       where r.template_id=t.id and (t.owner_organisation_id is null or r.organisation_id=t.owner_organisation_id)
       and not exists(select from private.reader_company_blocks b where b.organisation_id=r.organisation_id))
 ))"#,
    ),
    Projection::new(
        "comment_visible",
        r#"select c.id,c.author_id,p.display_name author_name,
 case when c.deleted_at is null then c.body else '' end body,
 c.version,c.hidden,c.deleted_at is not null withdrawn,
 case when c.hidden and (a.actor_id=c.author_id or a.moderator) then c.moderation_reason else '' end moderation_reason,
 c.created_at,c.updated_at,c.author_id=a.actor_id mine
 from private.comment_resource_scope a join private.resource_comments c
 on (a.kind='job' and c.job_id=a.resource_id) or (a.kind='template' and c.template_id=a.resource_id)
 join public.profiles p on p.id=c.author_id
 where (not c.hidden or c.author_id=a.actor_id or a.moderator) and current_setting('request.path',true)='/rpc/resource_comments'"#,
    ),
    Projection::new(
        "comment_actor_receipt",
        r#"select c.id,c.job_id,c.template_id,c.body,c.version from private.comment_resource_scope a
 join private.resource_comments c on c.author_id=a.actor_id
 and c.request_id=nullif(current_setting('luminovia.comment_request',true),'')::uuid
 where not a.archived and current_setting('request.path',true)='/rpc/add_resource_comment'"#,
    ),
    Projection::new(
        "comment_author_times",
        r#"select c.created_at from private.comment_resource_scope a
 left join lateral (select item.created_at from private.resource_comments item
 where item.author_id=a.actor_id order by item.created_at desc limit 100) c on true
 where not a.archived and current_setting('request.path',true)='/rpc/add_resource_comment'"#,
    ),
    Projection::new(
        "comment_teaching_run",
        r#"select r.id,r.time_zone,a.id actor_id,
 exists(select from private.reader_grants where permission='courses.manage') manager
 from private.reader_identity a cross join private.reader_installation i
 join public.course_runs r on r.id=nullif(current_setting('luminovia.comment_teaching_run',true),'')::uuid
 where a.operational and i.edition='internal' and r.archived_at is null and (
 current_setting('request.path',true)='/rpc/course_teaching_outline_access' or
 (current_setting('request.path',true)='/rpc/mark_course_exam_prepared' and i.enabled))"#,
    ),
    Projection::new(
        "comment_teaching_candidates",
        r#"select r.id,p.id lecturer_id,s.id slot_id,s.starts_at,s.ends_at,r.time_zone
 from private.comment_teaching_run r join public.jobs j on j.course_run_id=r.id and j.status<>'archived'
 join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 join public.assignment_sessions s on s.claim_id=c.id and s.released_at is null
 where (p.id=r.actor_id or (r.manager and current_setting('request.path',true)='/rpc/course_teaching_outline_access'))
 and (exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
   or (exists(select from public.user_roles u where u.user_id=p.id and u.role='admin')
   and exists(select from public.user_roles u join public.role_permissions rp on rp.role=u.role
      where u.user_id=p.id and rp.permission='jobs.manage')))
 and s.starts_at<s.ends_at
 and (current_setting('request.path',true)='/rpc/mark_course_exam_prepared'
 or exists(select from private.course_teaching_outlines o join public.document_versions v
  on v.id=o.version_id and v.uploaded_by=o.lecturer_id
  where o.course_run_id=r.id and o.lecturer_id=p.id
    and o.version_id=nullif(current_setting('luminovia.comment_teaching_version',true),'')::uuid))"#,
    ),
    // Bind the exact session seen by the Rust policy. A changed time, role,
    // zone, claim or outline can no longer satisfy the same permit.
    Projection::new(
        "comment_teaching_staff",
        r#"select c.id,c.lecturer_id from private.comment_teaching_candidates c
 where c.slot_id=nullif(current_setting('luminovia.comment_slot_id',true),'')::uuid
 and c.lecturer_id=nullif(current_setting('luminovia.comment_teacher',true),'')::uuid
 and c.starts_at=nullif(current_setting('luminovia.comment_start',true),'')::timestamptz
 and c.ends_at=nullif(current_setting('luminovia.comment_end',true),'')::timestamptz
 and c.time_zone=current_setting('luminovia.comment_zone',true)"#,
    ),
    built_view!("comment_teaching_outline", comment_teaching_outline()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
       "comment_add_",
       "current_setting('request.path',true)='/rpc/add_resource_comment' and exists(select from private.comment_resource_scope where not archived)",
       &[
          ("row","id,job_id,template_id,author_id,request_id,body","private.resource_comments",
           "author_id=auth.uid() and request_id=nullif(current_setting('luminovia.comment_request',true),'')::uuid
            and exists(select from private.comment_resource_scope a where not a.archived and (
             (a.kind='job' and job_id=a.resource_id and template_id is null)
             or (a.kind='template' and template_id=a.resource_id and job_id is null)))",
           "select(id),insert(job_id,template_id,author_id,request_id,body)"),
          ("audit","actor_id,action,resource_id","public.audit_events",
           "actor_id=auth.uid() and action='comment.created' and resource_id in(select id from private.comment_actor_receipt)","insert"),
       ],
    )?;
    c.install(
       "comment_edit_",
       "current_setting('request.path',true)='/rpc/edit_resource_comment' and exists(select from private.comment_resource_scope where not archived)",
       &[
          ("row","id,version,body,hidden,moderation_reason,deleted_at,updated_at","private.resource_comments",
           "author_id=auth.uid() and id in(select comment_id from private.comment_resource_scope where not archived)",
           "select,update(version,body,updated_at)"),
          ("revision","comment_id,version,actor_id,previous_body,action","private.resource_comment_revisions",
           "actor_id=auth.uid() and action='edit' and comment_id in(select id from private.comment_edit_row where deleted_at is null)",
           "insert"),
          ("audit","actor_id,action,resource_id","public.audit_events",
           "actor_id=auth.uid() and action='comment.edited' and resource_id in(select id from private.comment_edit_row where deleted_at is null)",
           "insert"),
       ],
    )?;
    c.install(
       "comment_moderate_",
       "current_setting('request.path',true)='/rpc/moderate_resource_comment' and exists(select from private.comment_resource_scope where moderator)",
       &[
          ("row","id,version,body,hidden,moderation_reason,deleted_at,updated_at","private.resource_comments",
           "id in(select comment_id from private.comment_resource_scope where moderator)",
           "select,update(version,hidden,moderation_reason,updated_at)"),
          ("revision","comment_id,version,actor_id,previous_body,action,reason","private.resource_comment_revisions",
           "actor_id=auth.uid() and action in ('hide','restore') and comment_id in(select id from private.comment_moderate_row where deleted_at is null)",
           "insert"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action in ('comment.hidden','comment.restored')
            and resource_id in(select id from private.comment_moderate_row where deleted_at is null)",
           "insert"),
       ],
    )?;
    c.install(
       "comment_teaching_write_",
       "current_setting('request.path',true)='/rpc/mark_course_exam_prepared' and exists(select from private.comment_teaching_run)",
       &[
          ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("exam","run_id,version","private.course_exam_settings",
           "required and run_id in(select id from private.comment_teaching_staff where lecturer_id=auth.uid())",
           "select,update(run_id)"),
          ("preparation","run_id,lecturer_id,exam_version,prepared_at","private.course_exam_preparation",
           "(run_id,lecturer_id) in(select id,lecturer_id from private.comment_teaching_staff where lecturer_id=auth.uid())",
           "select,insert(run_id,lecturer_id,exam_version),update(exam_version,prepared_at)"),
       ],
    )
}

fn comment_teaching_outline() -> sea_query::SelectStatement {
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, extension::postgres::PgBinOper};

    Query::select()
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("v", "mime_type"), ("v", "size_bytes"), ("v", "sha256")])
        .from_as(("private", "comment_teaching_staff"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_teaching_outlines"),
            "o",
            Expr::col(("o", "course_run_id"))
                .equals(("s", "id"))
                .and(Expr::col(("o", "lecturer_id")).equals(("s", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("o", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).equals(("o", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(path().eq("/rpc/course_teaching_outline_access"))
        .and_where(Expr::col(("v", "id")).eq(setting_uuid("luminovia.comment_teaching_version")))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("o", "lecturer_id")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("o", "lecturer_id")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(crate::file_receipts::unfenced())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .take()
}
