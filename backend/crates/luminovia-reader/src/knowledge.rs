//! Course taxonomy, module training history and wiki/forum category scopes.
use crate::{
    Projection,
    commands::{Commands, distinct, path, scalar_field, setting},
    reader_scope::{grant, lecturer, teaching_role},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("knowledge_actor", actor()),
    built_view!("knowledge_categories", categories()),
    built_view!("knowledge_topics", topics()),
    built_view!("knowledge_courses", courses()),
    built_view!("knowledge_module", module()),
    built_view!("knowledge_activity", activity()),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}

pub(super) fn staff() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take(),
    )
}

fn actor() -> SelectStatement {
    Query::select()
        .columns(["id", "target", "jobs", "courses", "verify"])
        .expr_as(grant("wiki.manage"), "wiki")
        .expr_as(grant("forum.moderate"), "moderator")
        .expr_as(grant("taxonomy.manage"), "editor")
        .expr_as(staff(), "staff")
        .from(("private", "catalogue_actor"))
        .take()
}

fn categories() -> SelectStatement {
    let forum = col("c", "kind").eq("forum").and(col("a", "moderator"));
    let wiki = col("c", "kind").eq("wiki").and(col("a", "wiki"));
    Query::select()
        .columns(["id", "slug", "label_de", "label_en", "archived", "kind"].map(|k| ("c", k)))
        .from_as(("public", "knowledge_categories"), "c")
        .from_as(("private", "knowledge_actor"), "a")
        .and_where(col("a", "staff"))
        .and_where(col("c", "archived").not().or(forum).or(wiki))
        .take()
}
fn topics() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "kind",
                "label_de",
                "label_en",
                "description_de",
                "description_en",
                "aliases",
                "archived_at",
                "version",
                "parent_id",
            ]
            .map(|k| ("t", k)),
        )
        .from_as(("public", "topics"), "t")
        .from_as(("private", "knowledge_actor"), "a")
        .and_where(col("a", "editor").or(col("t", "archived_at").is_null()))
        .take()
}

fn runs() -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("public", "course_runs"), "r")
        .and_where(col("r", "template_id").equals(("t", "id")))
        .take()
}

// A template without an owner must have runs in exactly the caller's company.
// A run with an unknown organisation prevents inferring exclusive ownership.
pub(super) fn template_client() -> Expr {
    let direct = col("t", "owner_organisation_id").in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "reader_lms_clients"))
            .take(),
    );
    let local = runs()
        .and_where(col("r", "organisation_id").equals(("c", "organisation_id")))
        .take();
    let foreign = runs()
        .and_where(distinct(
            col("r", "organisation_id"),
            col("c", "organisation_id"),
        ))
        .take();
    let exclusive = Query::select()
        .expr(1)
        .from_as(("private", "reader_lms_clients"), "c")
        .and_where(Expr::exists(local))
        .and_where(Expr::exists(foreign).not())
        .take();
    direct.or(col("t", "owner_organisation_id")
        .is_null()
        .and(Expr::exists(exclusive)))
}

fn teaching() -> Expr {
    let blocked = Query::select()
        .expr(1)
        .from_as(("private", "reader_company_blocks"), "b")
        .and_where(col("b", "organisation_id").equals(("r", "organisation_id")))
        .take();
    let assigned = Query::select()
        .expr(1)
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            col("j", "id").equals(("c", "job_id")),
        )
        .and_where(col("j", "course_run_id").equals(("r", "id")))
        .and_where(col("c", "status").eq("confirmed"))
        .and_where(col("c", "lecturer_id").equals(("a", "id")))
        .take();
    teaching_role()
        .and(Expr::exists(blocked).not())
        .and(Expr::exists(assigned))
}

fn courses() -> SelectStatement {
    let learner = Query::select()
        .expr(1)
        .from_as(("private", "learning_file_context"), "f")
        .and_where(col("f", "id").equals(("r", "id")))
        .and_where(col("f", "learner"))
        .and_where(col("f", "premium"))
        .take();
    let scoped = runs()
        .and_where(
            col("t", "owner_organisation_id")
                .is_null()
                .or(col("t", "owner_organisation_id").equals(("r", "organisation_id"))),
        )
        .and_where(teaching().or(Expr::exists(learner)))
        .take();
    Query::select()
        .columns([("ct", "topic_id"), ("t", "id"), ("t", "title")])
        .from_as(("public", "course_template_topics"), "ct")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            col("t", "id").equals(("ct", "template_id")),
        )
        .join_as(
            sea_query::JoinType::CrossJoin,
            ("private", "knowledge_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            col("a", "courses")
                .or(template_client())
                .or(Expr::exists(scoped)),
        )
        .take()
}
fn module() -> SelectStatement {
    let teacher = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "p")
        .and_where(col("p", "id").equals(("a", "target")))
        .and_where(col("p", "active"))
        .and_where(lecturer(("p", "id")))
        .take();
    Query::select()
        .columns([
            ("b", "organisation_id"),
            ("b", "module_key"),
            ("a", "target"),
        ])
        .expr_as(Expr::exists(teacher), "teacher")
        .from_as(("private", "training_block_imports"), "b")
        .join_as(
            InnerJoin,
            ("private", "knowledge_actor"),
            "a",
            col("a", "jobs")
                .and(col("a", "courses"))
                .and(col("a", "verify")),
        )
        .and_where(
            col("b", "job_id")
                .cast_as("text")
                .eq(setting("luminovia.module_job")),
        )
        .take()
}
fn activity() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("s", "ends_at")])
        .from_as(("private", "knowledge_module"), "m")
        .join_as(
            InnerJoin,
            ("private", "training_block_imports"),
            "b",
            col("b", "organisation_id")
                .equals(("m", "organisation_id"))
                .and(col("b", "module_key").equals(("m", "module_key"))),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            col("c", "job_id")
                .equals(("b", "job_id"))
                .and(col("c", "lecturer_id").equals(("m", "target")))
                .and(col("c", "status").eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            col("s", "claim_id")
                .equals(("c", "id"))
                .and(col("s", "released_at").is_null()),
        )
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let can = |field| scalar_field("knowledge_actor", field);
    let category = Expr::col("kind")
        .eq("wiki")
        .and(can("wiki"))
        .or(Expr::col("kind").eq("forum").and(can("moderator")));
    c.install_built(
        "knowledge_write_",
        path().eq("/rpc/save_knowledge_category"),
        &[(
            "categories",
            "id,kind,slug,label_de,label_en,archived",
            "public.knowledge_categories",
            category,
            "select,insert,update(slug,label_de,label_en,archived)",
        )],
    )?;
    let edit = path()
        .is_in([
            "/rpc/save_taxonomy_topic",
            "/rpc/set_taxonomy_topic_archived",
        ])
        .and(can("editor"));
    c.install_built("knowledge_write_",edit,&[
("topics","id,label_de,label_en,description_de,description_en,kind,parent_id,aliases,archived_at,version","public.topics",Expr::val(true),"select,insert,update(label_de,label_en,description_de,description_en,kind,parent_id,aliases,archived_at,version)")])?;
    let selected = Expr::tuple(["organisation_id", "module_key", "lecturer_id"].map(Expr::col))
        .in_subquery(
            Query::select()
                .columns(["organisation_id", "module_key", "target"])
                .from(("private", "knowledge_module"))
                .take(),
        );
    c.install_built(
        "knowledge_write_",
        path().eq("/rpc/set_training_module_qualification"),
        &[(
            "qualifications",
            "organisation_id,module_key,lecturer_id,state",
            "private.training_module_qualifications",
            selected,
            "select,insert,update(state)",
        )],
    )
}

#[test]
fn course_access_keeps_company_and_learner_boundaries() {
    let sql = courses().to_string(sea_query::PostgresQueryBuilder);
    for rule in [
        "IS DISTINCT FROM",
        "reader_company_blocks",
        "confirmed",
        "learner",
        "premium",
    ] {
        assert!(sql.contains(rule), "{sql}");
    }
}
