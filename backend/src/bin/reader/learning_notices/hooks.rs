//! Offline verification of the deployed LMS hooks. A guarded trigger only
//! bypasses its legacy effect for the dedicated writer and matching Rust row.
use std::io::{self, Write};

struct Hook {
    table: &'static str,
    event: &'static str,
    name: &'static str,
    routine: &'static str,
    original: &'static str,
    original_ddl: &'static str,
    body: &'static str,
    guard: &'static str,
}

const HOOKS: &[Hook] = &[
    Hook {
        table: "private.course_preparation_items",
        event: "AFTER UPDATE",
        name: "notify_preparation_change",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_preparation_change AFTER UPDATE ON private.course_preparation_items FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and current_setting('luminovia.ws_action',true)='preparation_toggle'
 and current_setting('luminovia.learning_notice_kind',true)='course_preparation_updated' and new.id::text=current_setting('luminovia.learning_notice_row',true) and new.updated_by=auth.uid()"#,
    },
    Hook {
        table: "private.course_questions",
        event: "AFTER INSERT OR UPDATE",
        name: "notify_question_change",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_question_change AFTER INSERT OR UPDATE ON private.course_questions FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and ((current_setting('luminovia.ws_action',true)='question' and current_setting('luminovia.learning_notice_kind',true)='course_question' and new.author_id=auth.uid())
 or (current_setting('luminovia.ws_action',true)='answer' and current_setting('luminovia.learning_notice_kind',true)='course_answer' and new.id::text=current_setting('luminovia.learning_notice_row',true) and new.answered_by=auth.uid()))"#,
    },
    Hook {
        table: "private.course_resources",
        event: "AFTER INSERT OR UPDATE OF removed_at",
        name: "notify_course_resource",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_course_resource AFTER INSERT OR UPDATE OF removed_at ON private.course_resources FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and current_setting('luminovia.ws_action',true)='resource_share' and current_setting('luminovia.learning_notice_kind',true)='course_resource_shared'
 and new.version_id::text=current_setting('luminovia.learning_notice_row',true)
 and new.audience=current_setting('luminovia.learning_notice_qualifier',true) and new.removed_at is null"#,
    },
    Hook {
        table: "private.course_quiz_versions",
        event: "AFTER INSERT",
        name: "notify_course_quiz",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_course_quiz AFTER INSERT ON private.course_quiz_versions FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"((current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and current_setting('luminovia.ws_action',true)='quiz_config') or (current_setting('request.path',true)='/rpc/course_question_bank_action' and new.run_id::text=current_setting('luminovia.learning_notice_run',true)))
 and current_setting('luminovia.learning_notice_kind',true)='course_quiz_published' and new.version::text=current_setting('luminovia.learning_notice_revision',true) and new.published"#,
    },
    Hook {
        table: "private.course_attendance",
        event: "AFTER INSERT OR UPDATE",
        name: "notify_course_attendance",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_course_attendance AFTER INSERT OR UPDATE ON private.course_attendance FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"((current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='attendance_verify'
 and current_setting('luminovia.workspace_run',true)=current_setting('luminovia.learning_notice_run',true))
 or (current_setting('request.path',true) in ('/rpc/save_course_session_attendance','/rpc/import_course_session_attendance')
 and current_setting('luminovia.att_run',true)=current_setting('luminovia.learning_notice_run',true)))
 and current_setting('luminovia.learning_notice_kind',true)='course_attendance_updated'
 and new.session_id::text=current_setting('luminovia.learning_notice_row',true) and new.user_id::text=current_setting('luminovia.learning_notice_person',true)"#,
    },
    Hook {
        table: "private.course_completion_records",
        event: "AFTER INSERT OR UPDATE",
        name: "notify_course_completion",
        routine: "notify_course_workspace_change",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_course_completion AFTER INSERT OR UPDATE ON private.course_completion_records FOR EACH ROW EXECUTE FUNCTION private.notify_course_workspace_change()"#,
        body: NOTIFY_COURSE_WORKSPACE_CHANGE,
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and ((current_setting('luminovia.ws_action',true)='completion_issue' and current_setting('luminovia.learning_notice_kind',true)='course_completion_issued'
 and new.user_id=auth.uid() and new.revoked_at is null) or (current_setting('luminovia.ws_action',true)='completion_revoke'
 and current_setting('luminovia.learning_notice_kind',true)='course_completion_revoked' and new.id::text=current_setting('luminovia.learning_notice_row',true) and new.revoked_by=auth.uid()))"#,
    },
    Hook {
        table: "public.course_enrolments",
        event: "AFTER INSERT OR UPDATE OF status",
        name: "academy_enrolment_notice",
        routine: "notify_academy_enrolment",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER academy_enrolment_notice AFTER INSERT OR UPDATE OF status ON public.course_enrolments FOR EACH ROW EXECUTE FUNCTION private.notify_academy_enrolment()"#,
        body: NOTIFY_ACADEMY_ENROLMENT,
        guard: r#"current_setting('request.path',true) in ('/rpc/manage_course_enrolment','/rpc/assign_company_participant_courses')
 and current_setting('luminovia.learning_notice_kind',true)='academy_course_enrolled' and new.course_run_id::text=current_setting('luminovia.learning_notice_run',true) and new.user_id::text=current_setting('luminovia.learning_notice_person',true) and new.status='enrolled'"#,
    },
    Hook {
        table: "private.course_weighted_releases",
        event: "AFTER INSERT",
        name: "notify_weighted_grade_release",
        routine: "notify_lms_grade_release",
        original: r#"true"#,
        original_ddl: r#"CREATE TRIGGER notify_weighted_grade_release AFTER INSERT ON private.course_weighted_releases FOR EACH ROW EXECUTE FUNCTION private.notify_lms_grade_release()"#,
        body: NOTIFY_LMS_GRADE_RELEASE,
        guard: r#"current_setting('request.path',true)='/rpc/course_weighted_gradebook_command' and current_setting('luminovia.learning_notice_kind',true)='course_weighted_grade_released'
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and new.user_id::text=current_setting('luminovia.learning_notice_person',true)
 and new.revision::text=current_setting('luminovia.learning_notice_revision',true) and new.released_by=auth.uid()"#,
    },
    Hook {
        table: "private.course_text_exam_reviews",
        event: "AFTER UPDATE OF released_at",
        name: "notify_text_exam_grade_release",
        routine: "notify_lms_grade_release",
        original: r#"(((old.released_at IS NULL) AND (new.released_at IS NOT NULL)))"#,
        original_ddl: r#"CREATE TRIGGER notify_text_exam_grade_release AFTER UPDATE OF released_at ON private.course_text_exam_reviews FOR EACH ROW WHEN (((old.released_at IS NULL) AND (new.released_at IS NOT NULL))) EXECUTE FUNCTION private.notify_lms_grade_release()"#,
        body: NOTIFY_LMS_GRADE_RELEASE,
        guard: r#"current_setting('request.path',true)='/rpc/course_text_exam_action' and current_setting('luminovia.learning_notice_kind',true)='course_text_exam_graded'
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and new.learner_id::text=current_setting('luminovia.learning_notice_person',true)
 and new.revision::text=current_setting('luminovia.learning_notice_revision',true) and new.exam_revision::text=current_setting('luminovia.learning_notice_qualifier',true) and new.released_by=auth.uid()"#,
    },
    Hook {
        table: "private.course_assignments",
        event: "AFTER UPDATE OF published_version",
        name: "notify_course_assignment_publication",
        routine: "notify_course_assignment_publication",
        original: r#"(((old.published_version IS NULL) AND (new.published_version IS NOT NULL)))"#,
        original_ddl: r#"CREATE TRIGGER notify_course_assignment_publication AFTER UPDATE OF published_version ON private.course_assignments FOR EACH ROW WHEN (((old.published_version IS NULL) AND (new.published_version IS NOT NULL))) EXECUTE FUNCTION private.notify_course_assignment_publication()"#,
        body: NOTIFY_COURSE_ASSIGNMENT_PUBLICATION,
        guard: r#"current_setting('request.path',true)='/rpc/course_assignment_action' and current_setting('luminovia.learning_notice_kind',true)='course_assignment_published'
 and new.run_id::text=current_setting('luminovia.learning_notice_run',true) and new.id::text=current_setting('luminovia.learning_notice_row',true)"#,
    },
];

pub(crate) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PROBE: &str = "luminovia_learning_notice_check";
    for Hook {
        table,
        event,
        name,
        routine,
        original,
        original_ddl,
        body,
        guard,
    } in HOOKS
    {
        let condition =
            format!("({original}) and (session_user='{login}'::name and ({guard})) is not true");
        let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
        writeln!(
            out,
            r#"create trigger {PROBE} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
select (case when exists(select from pg_trigger t join pg_proc p on p.oid=t.tgfoid
 join pg_language l on l.oid=p.prolang join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname='{PROBE}'
 where t.tgrelid='{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()') and l.lanname='plpgsql'
 and p.prokind='f' and p.provolatile='v' and p.proparallel='u' and not p.proretset and not p.proisstrict
 and p.prorettype='trigger'::regtype and p.prosecdef and p.proconfig=array['search_path=""']::text[]
 and btrim(regexp_replace(p.prosrc,'[[:space:]]+',' ','g'))=$body${body}$body$
 and (pg_get_triggerdef(t.oid)=$expected${original_ddl}$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER {PROBE} ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PROBE} on {table};
create or replace trigger {name} {event} on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning notices v1';"#
        )?;
    }
    Ok(())
}

const NOTIFY_COURSE_WORKSPACE_CHANGE: &str = r#"declare
  run_id uuid;
  event_kind text;
  resource uuid;
  recipient uuid;
  only_user uuid;
  allow_clients boolean := false;
  allow_learners boolean := false;
  allow_staff boolean := false;
begin
  if tg_table_name = 'course_preparation_items' then
    if tg_op = 'INSERT' or new.done is not distinct from old.done then return new; end if;
    run_id := new.run_id; event_kind := 'course_preparation_updated';
    resource := new.id; allow_clients := new.client_visible; allow_staff := true;
  elsif tg_table_name = 'course_questions' then
    if tg_op = 'UPDATE' and new.answer is not distinct from old.answer then return new; end if;
    run_id := new.run_id; resource := new.id;
    if tg_op = 'INSERT' then event_kind := 'course_question'; allow_staff := true;
    else event_kind := 'course_answer'; only_user := new.author_id; end if;
  elsif tg_table_name = 'course_resources' then
    if new.removed_at is not null or (tg_op = 'UPDATE' and old.removed_at is null) then return new; end if;
    run_id := new.run_id; event_kind := 'course_resource_shared'; resource := new.id;
    allow_staff := true; allow_clients := new.audience in ('client', 'all');
    allow_learners := new.audience in ('participants', 'all');
  elsif tg_table_name = 'course_quiz_versions' then
    if not new.published or not exists (
      select 1 from private.course_quizzes quiz
      where quiz.run_id = new.run_id and quiz.version = new.version
    ) then return new; end if;
    run_id := new.run_id; event_kind := 'course_quiz_published';
    resource := new.run_id; allow_learners := true;
  elsif tg_table_name = 'course_attendance' then
    if tg_op = 'UPDATE' and new.state is not distinct from old.state and
       new.minutes is not distinct from old.minutes then return new; end if;
    select session.course_run_id into run_id
    from public.course_sessions session where session.id = new.session_id;
    event_kind := 'course_attendance_updated'; resource := new.session_id;
    only_user := new.user_id;
  elsif tg_table_name = 'course_completion_records' then
    if tg_op = 'UPDATE' and new.revoked_at is not distinct from old.revoked_at then return new; end if;
    run_id := new.run_id;
    event_kind := case when new.revoked_at is null
      then 'course_completion_issued' else 'course_completion_revoked' end;
    resource := new.id; only_user := new.user_id;
  end if;
  if run_id is null then return new; end if;
  if (select edition from private.installation_identity) = 'internal' then
    if not private.company_premium_enabled((select course.organisation_id from public.course_runs course where course.id = run_id)) then return new; end if;
  elsif event_kind not in ('course_resource_shared','course_attendance_updated','course_completion_issued','course_completion_revoked')
      or private.academy_course_access_status() is distinct from 'active' then
    return new;
  end if;
  for recipient in
    select profile.id from (
      select only_user user_id where only_user is not null
      union select enrolment.user_id from public.course_enrolments enrolment
        where allow_learners and enrolment.course_run_id = run_id
          and enrolment.status in ('enrolled', 'completed')
      union select claim.lecturer_id from public.job_claims claim
        join public.jobs job on job.id = claim.job_id
        where allow_staff and job.course_run_id = run_id
          and claim.status = 'confirmed' and private.lecturer_user(claim.lecturer_id)
      union select membership.user_id from public.course_runs course
        join public.client_organisation_memberships membership
          on membership.organisation_id = course.organisation_id
        join public.user_roles role on role.user_id = membership.user_id and role.role = 'client'
        where allow_clients and course.id = run_id and membership.removed_at is null and private.lms_company_membership_matches(membership.user_id, course.organisation_id)
    ) candidates
    join public.profiles profile on profile.id = candidates.user_id
    where profile.active and (profile.id is distinct from auth.uid() or (
      event_kind = 'course_completion_issued' and (select edition from private.installation_identity) <> 'internal'
    ))
  loop
    insert into public.notifications(user_id, kind, resource_id)
    values (recipient, event_kind, resource)
    on conflict (user_id, kind, resource_id) do update
      set created_at = clock_timestamp(), read_at = null;
  end loop;
  return new;
end;"#;

const NOTIFY_ACADEMY_ENROLMENT: &str = r#"begin
  if new.status is distinct from 'enrolled' or (tg_op = 'UPDATE' and old.status = new.status)
     or (select edition from private.installation_identity) = 'internal'
     or private.academy_course_access_status() is distinct from 'active' then
    return new;
  end if;
  insert into public.notifications(user_id,kind,resource_id)
  values(new.user_id,'academy_course_enrolled',new.course_run_id)
  on conflict(user_id,kind,resource_id) do update set created_at = clock_timestamp(), read_at = null;
  return new;
end;"#;

const NOTIFY_LMS_GRADE_RELEASE: &str = r#"declare
  recipient uuid;
  notification_kind text;
begin
  if tg_table_name = 'course_weighted_releases' then
    recipient := new.user_id;
    notification_kind := 'course_weighted_grade_released';
  else
    recipient := new.learner_id;
    notification_kind := 'course_text_exam_graded';
  end if;

  insert into public.notifications(user_id, kind, resource_id)
  values (recipient, notification_kind, new.run_id)
  on conflict (user_id, kind, resource_id)
  do update set read_at = null, created_at = clock_timestamp();
  return new;
end;"#;

const NOTIFY_COURSE_ASSIGNMENT_PUBLICATION: &str = r#"begin
  if auth.uid() is null or not private.course_submission_write_enabled() then
    return new;
  end if;

  insert into public.notifications(user_id, kind, resource_id)
  select enrolment.user_id, 'course_assignment_published', new.id
  from public.course_enrolments enrolment
  join public.course_runs run on run.id = enrolment.course_run_id
  join auth.users account on account.id = enrolment.user_id
  join private.notification_preferences preferences on preferences.user_id = enrolment.user_id
  where enrolment.course_run_id = new.run_id
    and enrolment.status = 'enrolled'
    and enrolment.user_id <> auth.uid()
    and run.archived_at is null
    and account.email_confirmed_at is not null
    and preferences.job_updates
    and private.active_company_participant(enrolment.user_id, run.organisation_id)
  on conflict (user_id, kind, resource_id) do nothing;
  return new;
end;"#;
