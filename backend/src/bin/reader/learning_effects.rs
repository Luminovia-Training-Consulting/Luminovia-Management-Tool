//! Copy and cleanup permissions for the exact revision or accepted attempt.
//! The offline installer keeps ordinary SQL writes on the legacy hooks.
use super::commands::Commands;
use std::io::{self, Write};

mod accepted {
    use super::quiz_version;
    use crate::commands::{Commands, path, setting, setting_uuid, uid};
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let run = setting_uuid("luminovia.quiz_effect_run");
        let version = quiz_version();
        let attempt = Query::select()
            .expr(1)
            .from_as(("private", "ws_writer"), "w")
            .join_as(
                InnerJoin,
                ("private", "course_quiz_attempts"),
                "a",
                Expr::col(("a", "run_id"))
                    .equals(("w", "id"))
                    .and(Expr::col(("a", "user_id")).eq(uid())),
            )
            .and_where(Expr::col(("w", "learner")))
            .and_where(Expr::col(("w", "premium")))
            .and_where(Expr::col(("w", "operation")).eq("quiz_attempt"))
            .and_where(Expr::col(("w", "id")).eq(run.clone()))
            .and_where(Expr::col(("a", "quiz_version")).eq(version.clone()))
            .and_where(
                Expr::col(("a", "request_id")).eq(setting_uuid("luminovia.quiz_effect_request")),
            )
            .take();
        let scope = path()
            .is_in([
                "/rpc/course_workspace_action",
                "/rpc/academy_learning_action",
            ])
            .and(setting("luminovia.quiz_draft_effect").eq("accepted-v1"))
            .and(Expr::exists(attempt));
        let owned = Expr::col("run_id")
            .eq(run)
            .and(Expr::col("quiz_version").eq(version))
            .and(Expr::col("user_id").eq(uid()));
        c.install_built(
            "learning_effect_",
            scope,
            &[(
                "accepted_quiz_draft",
                "run_id,quiz_version,user_id",
                "private.course_quiz_answer_drafts",
                owned,
                "select,delete",
            )],
        )
    }
}
mod superseded {
    use super::quiz_version;
    use crate::commands::{Commands, path, setting, setting_uuid};
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let run = setting_uuid("luminovia.quiz_effect_run");
        let version = quiz_version();
        let workspace = Query::select()
            .expr(1)
            .from_as(("private", "ws_writer"), "w")
            .and_where(Expr::col(("w", "id")).equals(("q", "run_id")))
            .and_where(Expr::col(("w", "staff")))
            .and_where(Expr::col(("w", "premium")))
            .and_where(Expr::col(("w", "operation")).eq("quiz_config"))
            .take();
        let assessment = Query::select()
            .expr(1)
            .from_as(("private", "assessment_course"), "c")
            .and_where(Expr::col(("c", "id")).equals(("q", "run_id")))
            .and_where(Expr::col(("c", "staff")))
            .and_where(Expr::col(("c", "writable")))
            .take();
        let saved = Query::select()
            .expr(1)
            .from_as(("private", "course_quizzes"), "q")
            .join_as(
                InnerJoin,
                ("private", "course_quiz_versions"),
                "v",
                Expr::col(("v", "run_id"))
                    .equals(("q", "run_id"))
                    .and(Expr::col(("v", "version")).equals(("q", "version"))),
            )
            .and_where(Expr::col(("q", "run_id")).eq(run.clone()))
            .and_where(Expr::col(("q", "version")).eq(version.clone()))
            .and_where(
                path()
                    .is_in([
                        "/rpc/course_workspace_action",
                        "/rpc/academy_learning_action",
                    ])
                    .and(Expr::exists(workspace))
                    .or(path()
                        .eq("/rpc/course_question_bank_action")
                        .and(Expr::exists(assessment))),
            )
            .take();
        let scope = setting("luminovia.quiz_draft_effect")
            .eq("superseded-v1")
            .and(Expr::exists(saved));
        c.install_built(
            "learning_effect_",
            scope,
            &[(
                "superseded_quiz_drafts",
                "run_id,quiz_version",
                "private.course_quiz_answer_drafts",
                Expr::col("run_id")
                    .eq(run)
                    .and(Expr::col("quiz_version").lt(version)),
                "select,delete",
            )],
        )
    }
}
mod wiki {
    use crate::commands::{Commands, path, setting, setting_uuid, uid};
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query};

    fn revision(name: &'static str) -> Expr {
        Expr::from(sea_query::Func::cust("nullif").arg(setting(name)).arg("")).cast_as("integer")
    }
    fn copied_from(table: &'static str, field: &'static str, attachment: bool) -> Expr {
        let source = if attachment {
            "learning_effect_previous_attachments"
        } else {
            "learning_effect_previous_templates"
        };
        let mut previous = Query::select();
        previous
            .expr(1)
            .from_as(("private", source), "a")
            .and_where(Expr::col(("a", "page_id")).equals((table, "page_id")))
            .and_where(Expr::col(("a", field)).equals((table, field)));
        if attachment {
            previous.and_where(Expr::col(("a", "added_by")).equals((table, "added_by")));
        }
        Expr::col("revision")
            .eq(revision("luminovia.wiki_effect_version"))
            .and(Expr::exists(previous))
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let target = setting_uuid("luminovia.wiki_target");
        let prior = revision("luminovia.wiki_effect_previous");
        let next = Query::select()
            .expr(1)
            .from_as(("private", "wiki_author_page"), "p")
            .join_as(
                InnerJoin,
                ("public", "wiki_revisions"),
                "v",
                Expr::col(("v", "page_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("v", "editor_id")).eq(uid()))
                    .and(Expr::col(("v", "version")).eq(revision("luminovia.wiki_effect_version"))),
            )
            .and_where(Expr::col(("p", "current_version")).eq(prior.clone()))
            .and_where(Expr::col(("p", "id")).eq(target.clone()))
            .and_where(Expr::col(("v", "version")).eq(Expr::col(("p", "current_version")).add(1)))
            .take();
        let scope = path()
            .eq("/rpc/save_wiki_page")
            .and(setting("luminovia.wiki_revision_effect").eq("rust-v1"))
            .and(Expr::exists(next));
        let previous = Expr::col("page_id")
            .eq(target)
            .and(Expr::col("revision").eq(prior));
        c.install_built(
            "learning_effect_",
            scope,
            &[
                (
                    "previous_attachments",
                    "page_id,revision,version_id,added_by",
                    "private.wiki_revision_attachments",
                    previous.clone(),
                    "select",
                ),
                (
                    "previous_templates",
                    "page_id,revision,template_id",
                    "private.wiki_revision_course_templates",
                    previous,
                    "select",
                ),
                (
                    "wiki_attachments",
                    "page_id,revision,version_id,added_by",
                    "private.wiki_revision_attachments",
                    copied_from("wiki_revision_attachments", "version_id", true),
                    "insert",
                ),
                (
                    "wiki_templates",
                    "page_id,revision,template_id",
                    "private.wiki_revision_course_templates",
                    copied_from("wiki_revision_course_templates", "template_id", false),
                    "insert",
                ),
            ],
        )
    }
}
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
    assert!(accepted.contains(r#""user_id" = (SELECT auth.uid())"#));
    let superseded = view("superseded_quiz_drafts");
    assert!(superseded.contains("/rpc/course_question_bank_action"));
    assert!(superseded.contains(r#""quiz_version" < "#));
}
