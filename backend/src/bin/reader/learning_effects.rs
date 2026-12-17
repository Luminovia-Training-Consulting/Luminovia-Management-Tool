//! Copy and cleanup permissions for the exact revision or accepted attempt.
//! The offline installer keeps ordinary SQL writes on the legacy hooks.
use super::commands::Commands;
use std::io::{self, Write};

#[path = "learning_effects/accepted.rs"]
mod accepted;
#[path = "learning_effects/superseded.rs"]
mod superseded;
#[path = "learning_effects/wiki.rs"]
mod wiki;

fn quiz_version() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Func};
    Expr::from(
        Func::cust("nullif")
            .arg(crate::commands::setting("luminovia.quiz_effect_version"))
            .arg(""),
    )
    .cast_as("integer")
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    wiki::commands(c)?;
    accepted::commands(c)?;
    superseded::commands(c)
}

struct Hook {
    table: &'static str,
    name: &'static str,
    routine: &'static str,
    privileged: bool,
    // Exact PostgreSQL 17 pg_get_functiondef fingerprint under pg_catalog.
    definition: &'static str,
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
        definition: "6956852ed080b19df6b26916ea2891da974eee25d58f7d5816205681dc25e6aa",
        guard: WIKI_GUARD,
    },
    Hook {
        table: "public.wiki_revisions",
        name: "copy_wiki_revision_course_templates",
        routine: "copy_wiki_revision_course_templates",
        privileged: true,
        definition: "55ffc150902fd65937ada1421d33e71b1b1433e1731fe5e688cf74ecbbc26621",
        guard: WIKI_GUARD,
    },
    Hook {
        table: "private.course_quiz_attempts",
        name: "course_quiz_answer_drafts_consumed",
        routine: "clear_accepted_quiz_answer_draft",
        privileged: false,
        definition: "ac046cb3ab8d4c0de92fde7a00c306ea73746ab914c513258f8dea536c62c0e2",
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
        definition: "f394cea08b59508480c98c2f3895d45dcabb5ba77e9773c662574e1540987a24",
        guard: r#"(current_setting('request.path',true)='/rpc/course_question_bank_action'
 or (current_setting('request.path',true) in ('/rpc/course_workspace_action','/rpc/academy_learning_action')
 and current_setting('luminovia.ws_action',true)='quiz_config'))
 and current_setting('luminovia.quiz_draft_effect',true)='superseded-v1'
 and new.run_id::text=current_setting('luminovia.quiz_effect_run',true)
 and new.version::text=current_setting('luminovia.quiz_effect_version',true)"#,
    },
];

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    HOOKS
        .iter()
        .map(|hook| {
            (
                hook.table.to_owned(),
                hook.name.to_owned(),
                hook.routine.to_owned(),
                hook.definition.to_owned(),
            )
        })
        .collect()
}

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
        definition,
        guard,
    } in HOOKS
    {
        let condition = format!("(session_user='{login}'::name and ({guard})) is not true");
        let expected = format!(
            "CREATE TRIGGER {name} AFTER INSERT ON {table} FOR EACH ROW EXECUTE FUNCTION private.{routine}()"
        );
        let verification = crate::learning_hook::LearningHook {
            table,
            name,
            routine,
            definition,
            privileged: *privileged,
            original: &expected,
        }
        .verify(login, [PROBE]);
        writeln!(
            out,
            r#"create trigger {PROBE} after insert on {table} for each row
when ({condition}) execute function private.{routine}();
{verification};
drop trigger {PROBE} on {table};
create or replace trigger {name} after insert on {table} for each row
when ({condition}) execute function private.{routine}();
comment on trigger {name} on {table} is 'Luminovia Rust learning effects v1';"#
        )?;
    }
    Ok(())
}

#[test]
fn effect_commands_bind_exact_wiki_revision_and_quiz_attempt() {
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("learning_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    let view = |name| {
        sql.split_once(&format!(
            "create or replace view private.learning_effect_{name} "
        ))
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
    };
    let attachments = view("wiki_attachments");
    assert!(attachments.contains(r#""a"."added_by" = "wiki_revision_attachments"."added_by""#));
    assert!(attachments.contains("luminovia.wiki_effect_previous"));
    let accepted = view("accepted_quiz_draft");
    assert!(accepted.contains("'accepted-v1'"));
    assert!(accepted.contains("luminovia.quiz_effect_request"));
    assert!(accepted.contains(r#""user_id" = auth.uid()"#));
    let superseded = view("superseded_quiz_drafts");
    assert!(superseded.contains("/rpc/course_question_bank_action"));
    assert!(superseded.contains(r#""quiz_version" < "#));
}
