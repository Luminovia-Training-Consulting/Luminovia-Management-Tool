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
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    definition: &'static str,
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "09d3ed9d2dada39a9f2511a21a836512cba5fba052bc2c406d0159b2190f24c4",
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
        definition: "14e3be9e8ed23320e5203579683a39702523216252054bc3c92657dc742374d8",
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
        definition: "be7e9d5f2a217e00c9d2485bdafbd933b5e920a153a2a4d0d33d908307f62477",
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
        definition: "be7e9d5f2a217e00c9d2485bdafbd933b5e920a153a2a4d0d33d908307f62477",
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
        definition: "7de3cde94dbf8d8ff5916643fe87c737606535a0430c6ba8eb2890794c2a072a",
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
        definition,
        guard,
    } in HOOKS
    {
        let condition =
            format!("({original}) and (session_user='{login}'::name and ({guard})) is not true");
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
 and encode(sha256(convert_to(pg_get_functiondef(p.oid),'UTF8')),'hex')='{definition}'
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

pub(crate) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS.iter().map(|h| {
        (
            h.table.to_owned(),
            h.name.to_owned(),
            h.routine.to_owned(),
            h.definition.to_owned(),
        )
    })
}
