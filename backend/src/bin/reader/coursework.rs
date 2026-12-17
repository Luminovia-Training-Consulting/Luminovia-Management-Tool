//! Course, assignment, round and actor are bound independently. Learner views
//! never expose peer identities, draft reviews or internal review notes.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn coursework_attachments() -> SelectStatement {
    Query::select()
        .columns([("v", "id"), ("d", "owner_id"), ("v", "mime_type")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("u", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("v", "uploaded_by")).equals(("d", "owner_id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "coursework_scope"),
            "s",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "mime_type")).is_in(["application/pdf", "text/plain"]))
        .and_where(crate::file_receipts::unfenced())
        .and_where(crate::file_receipts::accepted(Expr::col(("s", "edition"))))
        .take()
}

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "coursework_scope",
        r#"select c.id,c.organisation_id,c.manager,c.client,c.teacher,c.learner,c.edition,c.writable,
 c.manager or c.teacher staff,c.edition='internal' and c.client and not c.learner editor,
 nullif(current_setting('luminovia.work_assignment',true),'')::uuid task,
 nullif(current_setting('luminovia.work_round',true),'')::int round_id
 from private.learning_file_context c where c.id=nullif(current_setting('luminovia.work_run',true),'')::uuid
 and c.premium and (c.manager or c.teacher or c.learner or c.client)"#,
    ),
    Projection::new(
        "coursework_roster",
        r#"select e.user_id,e.status from private.coursework_scope s
 join public.course_enrolments e on e.course_run_id=s.id and e.status in('enrolled','completed')
 join public.profiles p on p.id=e.user_id and p.active
 join private.company_participant_memberships m on m.user_id=p.id and m.organisation_id=s.organisation_id and m.status='active'
 where exists(select from public.user_roles where user_id=p.id and role='participant')"#,
    ),
    Projection::new(
        "coursework_actor",
        r#"select s.*,auth.uid() actor,r.status,
 exists(select from private.course_submission_settings where run_id=s.id and enabled) intake
 from private.coursework_scope s left join private.coursework_roster r on r.user_id=auth.uid()"#,
    ),
    Projection::new(
        "coursework_cursor",
        r#"select v.id,v.created_at from private.coursework_scope s
 join private.course_submissions sub on sub.run_id=s.id and not sub.is_exam and sub.assignment_id is null
 join public.document_versions v on v.id=sub.version_id
 where v.uploaded_by=auth.uid() or s.manager or ((s.client or s.teacher) and v.uploaded_by in(select user_id from private.coursework_roster))"#,
    ),
    Projection::new(
        "coursework_files",
        r#"select v.id,v.original_name,v.size_bytes,v.created_at,d.owner_id=auth.uid() own,d.status,
 case when s.staff or s.client then p.display_name end participant
 from private.coursework_scope s join private.course_submissions sub on sub.run_id=s.id and not sub.is_exam and sub.assignment_id is null
 join public.document_versions v on v.id=sub.version_id and v.status='clean'
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id and d.deleted_at is null
 join public.profiles p on p.id=d.owner_id where sub.withdrawn_at is null
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (d.owner_id=auth.uid() or s.manager or ((s.client or s.teacher) and d.owner_id in(select user_id from private.coursework_roster)))"#,
    ),
    Projection::new(
        "coursework_definitions",
        r#"select a.id,a.published_version,d.version,d.title,d.due_at,d.max_attempts,d.rubric,to_jsonb(d) definition,
 d.version=a.current_version latest from private.coursework_scope s join private.course_assignments a on a.run_id=s.id
 join private.course_assignment_definitions d on d.assignment_id=a.id
 where s.staff or s.editor or (s.learner and d.version=a.published_version)"#,
    ),
    Projection::new(
        "coursework_extensions",
        r#"select e.user_id,e.version,e.due_at from private.coursework_scope s
 join private.course_assignments a on a.run_id=s.id and a.id=s.task
 join private.course_assignment_extensions e on e.assignment_id=a.id where s.staff or s.editor or e.user_id=auth.uid()"#,
    ),
    Projection::new(
        "coursework_teams",
        r#"select t.id,t.title,t.due_at,t.version,t.max_attempts,t.rubric,
 exists(select from private.course_assignment_attempts where team_id=t.id) locked,
 exists(select from private.course_assignment_team_members where team_id=t.id and user_id=auth.uid()) mine
 from private.coursework_scope s join private.course_assignments a on a.run_id=s.id and a.id=s.task
 join private.course_assignment_teams t on t.assignment_id=a.id where s.staff or
 (s.learner and exists(select from private.course_assignment_team_members where team_id=t.id and user_id=auth.uid()))"#,
    ),
    Projection::new(
        "coursework_members",
        r#"select m.team_id,m.user_id,r.status from private.coursework_teams t
 join private.course_assignment_team_members m on m.team_id=t.id left join private.coursework_roster r on r.user_id=m.user_id
 where (select staff from private.coursework_scope)"#,
    ),
    Projection::new(
        "coursework_attempts",
        r#"select f.id,f.user_id,p.display_name,p.active,f.team_id,f.attempt_no,f.file_version_id,f.file_name,f.submitted_at,
 t.title team_title,f.assignment_version,f.team_rubric,d.rubric,t.mine,
 exists(select from private.coursework_roster where user_id=f.user_id) current_member
 from private.coursework_scope s join private.course_assignments a on a.id=s.task and a.run_id=s.id
 join private.course_assignment_attempts f on f.assignment_id=a.id join public.profiles p on p.id=f.user_id
 join private.course_assignment_definitions d on d.assignment_id=a.id and d.version=f.assignment_version
 left join private.coursework_teams t on t.id=f.team_id
 where s.staff or (s.learner and ((f.team_id is null and f.user_id=auth.uid()) or t.mine))"#,
    ),
    Projection::new(
        "coursework_reviews",
        r#"select r.attempt_id,r.version,r.state,r.scores,r.feedback,case when s.staff then r.private_note end private_note
 from private.course_assignment_reviews r join private.coursework_attempts a on a.id=r.attempt_id cross join private.coursework_scope s
 where s.staff or r.state<>'draft'"#,
    ),
    Projection::new(
        "coursework_rounds",
        r#"select r.round_number,r.prompt,r.stage,r.assignment_rubric,r.scoring_rubric
 from private.lms_peer_rounds r join private.coursework_scope s on s.id=r.run_id where s.staff or s.learner"#,
    ),
    built_view!("coursework_attachments", coursework_attachments()),
    Projection::new(
        "coursework_entries",
        r#"select e.id,e.body,e.approved,e.revision,e.attachment_version,f.mime_type
 from private.coursework_scope s join private.lms_peer_entries e on e.run_id=s.id and e.round_number=s.round_id
 join private.coursework_roster p on p.user_id=e.user_id
 left join private.coursework_attachments f on f.id=e.attachment_version and f.owner_id=e.user_id
 where (s.learner and e.user_id=auth.uid()) or (s.staff and exists(select from private.coursework_rounds where round_number=s.round_id and stage='collecting'))"#,
    ),
    Projection::new(
        "coursework_outgoing",
        r#"select m.feedback,m.scores,a.body,a.attachment_version,f.mime_type from private.coursework_scope s
 join private.lms_peer_matches m on m.run_id=s.id and m.round_number=s.round_id
 join private.lms_peer_entries r on r.id=m.reviewer_entry and r.user_id=auth.uid()
 join private.lms_peer_entries a on a.id=m.author_entry and a.approved
 join private.coursework_roster p on p.user_id=a.user_id
 left join private.coursework_attachments f on f.id=a.attachment_version and f.owner_id=a.user_id where s.learner"#,
    ),
    Projection::new(
        "coursework_incoming",
        r#"select m.dispute,m.resolution,
 case when m.approved and (m.dispute is null or m.resolution is not null) then m.feedback end feedback,
 case when m.approved and (m.dispute is null or m.resolution is not null) then m.scores end scores
 from private.coursework_scope s join private.coursework_rounds rd on rd.round_number=s.round_id and rd.stage='released'
 join private.lms_peer_matches m on m.run_id=s.id and m.round_number=s.round_id
 join private.lms_peer_entries a on a.id=m.author_entry and a.user_id=auth.uid()
 join private.lms_peer_entries r on r.id=m.reviewer_entry join private.coursework_roster p on p.user_id=r.user_id
 where s.learner and (m.approved or m.dispute is not null)"#,
    ),
    Projection::new(
        "coursework_moderation",
        r#"select m.id,m.feedback,m.scores,m.approved,m.dispute,m.resolution from private.coursework_scope s
 join private.lms_peer_matches m on m.run_id=s.id and m.round_number=s.round_id
 join private.lms_peer_entries a on a.id=m.author_entry join private.coursework_roster p on p.user_id=a.user_id
 join private.lms_peer_entries r on r.id=m.reviewer_entry join private.coursework_roster q on q.user_id=r.user_id
 where s.staff and m.feedback is not null"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("cw_lock_","current_setting('request.path',true) in('/rpc/course_assignment_action','/rpc/course_peer_feedback_action','/rpc/set_course_submissions','/rpc/withdraw_course_submission') and (select writable from private.coursework_scope)",&[
 ("installation","singleton","private.installation_identity","singleton and edition<>'internal'","select,update(singleton)"),
 ("run","id","public.course_runs","id=(select id from private.coursework_scope)","select,update(id)"),
 ("company","id","public.organisations","id=(select organisation_id from private.coursework_scope)","select,update(id)"),
 ("platform","enabled","private.platform_lms_settings","enabled","select,update(enabled)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id=(select organisation_id from private.coursework_scope) and enabled and activation","select,update(organisation_id)"),
 ("account","id,email_confirmed_at","auth.users","id=auth.uid()","select,update(id)"),
 ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("client","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and organisation_id=(select organisation_id from private.coursework_scope) and removed_at is null","select,update(organisation_id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select id from public.jobs where course_run_id=(select id from private.coursework_scope))","select,update(id)"),
 ("subject","id","public.profiles","id in(select user_id from private.coursework_roster) and (id=auth.uid() or (select staff or client from private.coursework_scope))","select,update(id)"),
 ("participant","user_id","public.user_roles","user_id in(select id from private.cw_lock_subject) and role='participant'","select,update(user_id)"),
 ("membership","user_id","private.company_participant_memberships","status='active' and organisation_id=(select organisation_id from private.coursework_scope) and user_id in(select id from private.cw_lock_subject)","select,update(user_id)"),
 ("enrolment","user_id,status","public.course_enrolments","course_run_id=(select id from private.coursework_scope) and user_id in(select id from private.cw_lock_subject)","select,update(user_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((resource_id=(select id from private.coursework_scope) and action in('course_assignment.save','course_assignment.publish','course_assignment.extend','course_assignment.submit','course_assignment.review','course_assignment.save_team','course_assignment.remove_team','course_submissions.enabled','course_submissions.disabled','course.peer_feedback.open','course.peer_feedback.approve_entry','course.peer_feedback.approve_feedback','course.peer_feedback.start','course.peer_feedback.release','course.peer_feedback.resolve')) or (action='course_submissions.withdrawn' and resource_id=nullif(current_setting('luminovia.work_file',true),'')::uuid))","insert")
 ])?;
    c.install("cw_settings_","current_setting('request.path',true)='/rpc/set_course_submissions' and (select writable and (manager or client) from private.coursework_scope)",&[
 ("intake","run_id,enabled","private.course_submission_settings","run_id=(select id from private.coursework_scope)","select,insert,update(enabled)")
 ])?;
    c.install("cw_remove_","current_setting('request.path',true)='/rpc/withdraw_course_submission' and (select writable and (manager or client or (learner and intake and status='enrolled')) from private.coursework_actor)",&[
 ("uploader","id,uploaded_by","public.document_versions","id=nullif(current_setting('luminovia.work_file',true),'')::uuid and id in(select id from private.coursework_files where own or (select manager or client from private.coursework_scope))","select"),
 ("file","version_id,withdrawn_at","private.course_submissions","run_id=(select id from private.coursework_scope) and not is_exam and assignment_id is null and version_id in(select id from private.cw_remove_uploader)","select,update(withdrawn_at)")
 ])?;
    c.install("cw_assign_","current_setting('request.path',true)='/rpc/course_assignment_action' and (select writable and (staff or editor) from private.coursework_scope)",&[
 ("tasks","id,run_id,current_version,published_version","private.course_assignments","run_id=(select id from private.coursework_scope) and id=(select task from private.coursework_scope)","select,insert,update(current_version,published_version)"),
 ("definitions","assignment_id,version,title,instructions,due_at,max_attempts,rubric","private.course_assignment_definitions","assignment_id in(select id from private.cw_assign_tasks)","insert"),
 ("extensions","assignment_id,user_id,version,due_at","private.course_assignment_extensions","assignment_id in(select id from private.cw_assign_tasks) and user_id<>auth.uid() and user_id in(select user_id from public.course_enrolments where course_run_id=(select id from private.coursework_scope) and status='enrolled')","insert"),
 ("teams","id,assignment_id,title,due_at,version,max_attempts,rubric","private.course_assignment_teams","(select staff from private.coursework_scope) and assignment_id in(select id from private.cw_assign_tasks)","select,insert,update(title,due_at,version,max_attempts,rubric),delete"),
 ("members","assignment_id,team_id,user_id","private.course_assignment_team_members","team_id in(select id from private.cw_assign_teams) and assignment_id in(select id from private.cw_assign_tasks)","select,insert,delete"),
 ("reviews","attempt_id,version,state,scores,feedback,private_note","private.course_assignment_reviews","(select staff from private.coursework_scope) and attempt_id in(select id from private.coursework_attempts where user_id<>auth.uid())","insert"),
 ("notifications","user_id,kind,resource_id,created_at,read_at,id","public.notifications","(select staff from private.coursework_scope) and kind='course_assignment_feedback' and resource_id in(select id from private.coursework_attempts where user_id<>auth.uid())","select,insert(user_id,kind,resource_id),update(created_at,read_at)")
 ])?;
    c.install("cw_submit_","current_setting('request.path',true)='/rpc/course_assignment_action' and (select writable and learner and status='enrolled' from private.coursework_actor)",&[
 ("intake","version_id,expected_sha256,assignment_version","private.course_submissions","(run_id,assignment_id)=(select id,task from private.coursework_scope) and withdrawn_at is null and version_id=nullif(current_setting('luminovia.work_file',true),'')::uuid","select"),
 ("version","id,document_id,original_name","public.document_versions","uploaded_by=auth.uid() and status='clean' and (id,sha256) in(select version_id,expected_sha256 from private.cw_submit_intake)","select,update(id)"),
 ("document","id","public.documents","owner_id=auth.uid() and status='clean' and deleted_at is null and (id,current_version_id) in(select document_id,id from private.cw_submit_version) and id not in(select id from private.learning_file_fences)","select,update(id)"),
 ("attempt","id,assignment_id,assignment_version,user_id,attempt_no,file_version_id,file_name,team_id,team_rubric","private.course_assignment_attempts","assignment_id=(select task from private.coursework_scope) and user_id=auth.uid() and file_version_id in(select id from private.cw_submit_version where document_id in(select id from private.cw_submit_document))","select(id),insert")
 ])?;
    c.install("cw_peer_","current_setting('request.path',true)='/rpc/course_peer_feedback_action' and (select writable and (staff or learner) from private.coursework_scope)",&[
 ("rounds","run_id,round_number,prompt,assignment_rubric,scoring_rubric,stage","private.lms_peer_rounds","(select staff from private.coursework_scope) and (run_id,round_number)=(select id,round_id from private.coursework_scope)","select,insert,update(stage)"),
 ("assignment","id","private.course_assignments","run_id=(select id from private.coursework_scope where staff) and published_version is not null","select,update(id)"),
 ("attachment","id","public.document_versions","id in(select id from private.coursework_attachments where owner_id=auth.uid())","select"),
 ("capacity","id","private.lms_peer_entries","(run_id,round_number)=(select id,round_id from private.coursework_scope)","select"),
 ("own","id,run_id,round_number,user_id,revision,body,approved,attachment_version","private.lms_peer_entries","user_id=auth.uid() and (run_id,round_number)=(select id,round_id from private.coursework_scope where learner)","select,insert,delete,update(revision,body,approved,attachment_version)"),
 ("approve","id,revision,approved","private.lms_peer_entries","(run_id,round_number)=(select id,round_id from private.coursework_scope where staff) and user_id in(select user_id from private.coursework_roster)","select,update(approved)"),
 ("matches","id,run_id,round_number,author_entry,reviewer_entry,feedback,approved,dispute,resolution","private.lms_peer_matches","(run_id,round_number)=(select id,round_id from private.coursework_scope where staff)","select,insert,update(approved,resolution)"),
 ("outgoing","feedback,scores","private.lms_peer_matches","(run_id,round_number)=(select id,round_id from private.coursework_scope where learner) and reviewer_entry in(select id from private.cw_peer_own) and author_entry in(select id from private.lms_peer_entries where user_id in(select user_id from private.coursework_roster))","select,update(feedback,scores)"),
 ("incoming","dispute,approved,resolution","private.lms_peer_matches","(run_id,round_number)=(select id,round_id from private.coursework_scope where learner) and author_entry in(select id from private.cw_peer_own) and reviewer_entry in(select id from private.lms_peer_entries where user_id in(select user_id from private.coursework_roster))","select,update(dispute)")
 ])
}
