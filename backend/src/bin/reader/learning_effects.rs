//! Copy and cleanup permissions for the exact revision or accepted attempt.
//! The offline installer keeps ordinary SQL writes on the legacy hooks.
use super::commands::Commands;
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install(
        "learning_effect_",
        WIKI_COPY_SCOPE,
        &[
            ("previous_attachments", "page_id,revision,version_id,added_by", "private.wiki_revision_attachments",
             "page_id=nullif(current_setting('luminovia.wiki_target',true),'')::uuid
              and revision=nullif(current_setting('luminovia.wiki_effect_previous',true),'')::integer",
             "select"),
            ("previous_templates", "page_id,revision,template_id", "private.wiki_revision_course_templates",
             "page_id=nullif(current_setting('luminovia.wiki_target',true),'')::uuid
              and revision=nullif(current_setting('luminovia.wiki_effect_previous',true),'')::integer",
             "select"),
            ("wiki_attachments", "page_id,revision,version_id,added_by", "private.wiki_revision_attachments",
             "revision=nullif(current_setting('luminovia.wiki_effect_version',true),'')::integer
              and exists(select from private.learning_effect_previous_attachments a
               where a.page_id=wiki_revision_attachments.page_id and a.version_id=wiki_revision_attachments.version_id
               and a.added_by=wiki_revision_attachments.added_by)",
             "insert"),
            ("wiki_templates", "page_id,revision,template_id", "private.wiki_revision_course_templates",
             "revision=nullif(current_setting('luminovia.wiki_effect_version',true),'')::integer
              and exists(select from private.learning_effect_previous_templates a
               where a.page_id=wiki_revision_course_templates.page_id and a.template_id=wiki_revision_course_templates.template_id)",
             "insert"),
        ],
    )?;
    c.install(
        "learning_effect_",
        ACCEPTED_QUIZ_SCOPE,
        &[("accepted_quiz_draft","run_id,quiz_version,user_id","private.course_quiz_answer_drafts",
         "run_id=nullif(current_setting('luminovia.quiz_effect_run',true),'')::uuid
          and quiz_version=nullif(current_setting('luminovia.quiz_effect_version',true),'')::integer and user_id=auth.uid()",
         "select,delete")],
    )?;
    c.install(
        "learning_effect_",
        SUPERSEDED_QUIZ_SCOPE,
        &[("superseded_quiz_drafts","run_id,quiz_version","private.course_quiz_answer_drafts",
         "run_id=nullif(current_setting('luminovia.quiz_effect_run',true),'')::uuid
          and quiz_version<nullif(current_setting('luminovia.quiz_effect_version',true),'')::integer",
         "select,delete")],
    )
}

const WIKI_COPY_SCOPE: &str = r#"current_setting('request.path',true)='/rpc/save_wiki_page'
 and current_setting('luminovia.wiki_revision_effect',true)='rust-v1'
 and exists(select from private.wiki_author_page p join public.wiki_revisions v on v.page_id=p.id
 and v.editor_id=auth.uid() and v.version=nullif(current_setting('luminovia.wiki_effect_version',true),'')::integer
 where p.current_version=nullif(current_setting('luminovia.wiki_effect_previous',true),'')::integer
 and p.id=nullif(current_setting('luminovia.wiki_target',true),'')::uuid and v.version=p.current_version+1)"#;

const ACCEPTED_QUIZ_SCOPE: &str = r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.quiz_draft_effect',true)='accepted-v1'
 and exists(select from private.ws_writer w join private.course_quiz_attempts a on a.run_id=w.id and a.user_id=auth.uid()
 where w.learner and w.premium and w.operation='quiz_attempt'
 and w.id=nullif(current_setting('luminovia.quiz_effect_run',true),'')::uuid
 and a.quiz_version=nullif(current_setting('luminovia.quiz_effect_version',true),'')::integer
 and a.request_id=nullif(current_setting('luminovia.quiz_effect_request',true),'')::uuid)"#;

const SUPERSEDED_QUIZ_SCOPE: &str = r#"current_setting('luminovia.quiz_draft_effect',true)='superseded-v1'
 and exists(select from private.course_quizzes q join private.course_quiz_versions v on (v.run_id,v.version)=(q.run_id,q.version)
 where q.run_id=nullif(current_setting('luminovia.quiz_effect_run',true),'')::uuid
 and q.version=nullif(current_setting('luminovia.quiz_effect_version',true),'')::integer
 and ((current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and exists(select from private.ws_writer w where w.id=q.run_id and w.staff and w.premium and w.operation='quiz_config'))
 or (current_setting('request.path',true)='/rpc/course_question_bank_action'
 and exists(select from private.assessment_course c where c.id=q.run_id and c.staff and c.writable))))"#;

struct Hook {
    table: &'static str,
    name: &'static str,
    routine: &'static str,
    privileged: bool,
    body: &'static str,
    guard: &'static str,
}

const WIKI_GUARD: &str = r#"current_setting('request.path',true)='/rpc/save_wiki_page'
 and current_setting('luminovia.wiki_revision_effect',true)='rust-v1'
 and new.editor_id=auth.uid()
 and new.page_id::text=current_setting('luminovia.wiki_target',true)
 and new.version::text=current_setting('luminovia.wiki_effect_version',true)"#;

const HOOKS: &[Hook] = &[
    Hook {
        table: "public.wiki_revisions",
        name: "copy_wiki_revision_attachments",
        routine: "copy_wiki_revision_attachments",
        privileged: true,
        body: "begin insert into private.wiki_revision_attachments(page_id,revision,version_id,added_by) select new.page_id,new.version,a.version_id,a.added_by from private.wiki_revision_attachments a where a.page_id=new.page_id and a.revision=new.version-1; return new; end",
        guard: WIKI_GUARD,
    },
    Hook {
        table: "public.wiki_revisions",
        name: "copy_wiki_revision_course_templates",
        routine: "copy_wiki_revision_course_templates",
        privileged: true,
        body: "begin insert into private.wiki_revision_course_templates(page_id,revision,template_id) select new.page_id,new.version,r.template_id from private.wiki_revision_course_templates r where r.page_id=new.page_id and r.revision=new.version-1; return new; end",
        guard: WIKI_GUARD,
    },
    Hook {
        table: "private.course_quiz_attempts",
        name: "course_quiz_answer_drafts_consumed",
        routine: "clear_accepted_quiz_answer_draft",
        privileged: false,
        body: "begin delete from private.course_quiz_answer_drafts where run_id = new.run_id and quiz_version = new.quiz_version and user_id = new.user_id; return null; end;",
        guard: r#"current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='quiz_attempt'
 and current_setting('luminovia.quiz_draft_effect',true)='accepted-v1'
 and new.run_id::text=current_setting('luminovia.quiz_effect_run',true)
 and new.quiz_version::text=current_setting('luminovia.quiz_effect_version',true)
 and new.user_id=auth.uid() and new.request_id::text=current_setting('luminovia.quiz_effect_request',true)"#,
    },
    Hook {
        table: "private.course_quiz_versions",
        name: "course_quiz_answer_drafts_superseded",
        routine: "clear_superseded_quiz_answer_drafts",
        privileged: false,
        body: "begin delete from private.course_quiz_answer_drafts where run_id = new.run_id and quiz_version < new.version; return null; end;",
        guard: r#"(current_setting('request.path',true)='/rpc/course_question_bank_action'
 or (current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='quiz_config'))
 and current_setting('luminovia.quiz_draft_effect',true)='superseded-v1'
 and new.run_id::text=current_setting('luminovia.quiz_effect_run',true)
 and new.version::text=current_setting('luminovia.quiz_effect_version',true)"#,
    },
];

// PostgreSQL normalizes trigger WHEN expressions when printing them. Parse a
// probe in the same installer transaction so repeated installs compare that
// exact normalized guard instead of accepting arbitrary conditions or comments.
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    const PROBE: &str = "luminovia_learning_effect_check";
    for Hook {
        table,
        name,
        routine,
        privileged,
        body,
        guard,
    } in HOOKS
    {
        let condition = format!("(session_user='{login}'::name and ({guard})) is not true");
        writeln!(
            out,
            r#"create trigger {PROBE} after insert on {table} for each row
when ({condition}) execute function private.{routine}();
select (case when exists(select from pg_trigger t join pg_proc p on p.oid=t.tgfoid
 join pg_language l on l.oid=p.prolang join pg_trigger probe on probe.tgrelid=t.tgrelid and probe.tgname='{PROBE}'
 where t.tgrelid='{table}'::regclass and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.{routine}()') and l.lanname='plpgsql'
 and p.prokind='f' and p.provolatile='v' and p.proparallel='u' and not p.proretset and not p.proisstrict
 and p.prorettype='trigger'::regtype and p.prosecdef={privileged}
 and p.proconfig=array['search_path=""']::text[]
 and btrim(regexp_replace(p.prosrc,'[[:space:]]+',' ','g'))=$body${body}$body$
 and (pg_get_triggerdef(t.oid)=$expected$CREATE TRIGGER {name} AFTER INSERT ON {table} FOR EACH ROW EXECUTE FUNCTION private.{routine}()$expected$
 or pg_get_triggerdef(t.oid)=replace(pg_get_triggerdef(probe.oid),'CREATE TRIGGER {PROBE} ','CREATE TRIGGER {name} ')))
 then '{login}' else '' end)::regrole;
drop trigger {PROBE} on {table};
create or replace trigger {name} after insert on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning effects v1';"#
        )?;
    }
    Ok(())
}
