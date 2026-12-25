//! Course drafts remain owner-bound, including after a course has been created.
use super::{
    Projection,
    commands::{Commands, distinct, member, path, scalar_field, setting, uid},
    reader_scope::grant,
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("creator_actor", actor()),
    built_view!("creator_budget", budget()),
    built_view!("creator_rows", rows()),
];
fn actor() -> SelectStatement {
    let client = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take(),
    );
    let internal = Expr::col(("a", "internal"));
    let courses = Expr::col(("a", "courses"));
    Query::select()
        .column(("a", "id"))
        .expr_as(courses.clone(), "manager")
        .column(("a", "internal"))
        .expr_as(
            internal
                .clone()
                .and(courses.clone())
                .and(grant("organisations.manage")),
            "enquiries",
        )
        .from_as(("private", "work_actor"), "a")
        .and_where(courses.or(internal.and(client)))
        .take()
}

fn membership(company: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(company))
            .take(),
    )
}

fn budget() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("b", "amount"),
            ("b", "currency"),
            ("b", "rate_unit"),
        ])
        .from_as(("public", "course_templates"), "t")
        .join_as(
            InnerJoin,
            ("private", "course_template_planning_budgets"),
            "b",
            Expr::col(("b", "template_id")).equals(("t", "id")),
        )
        .join_as(
            CrossJoin,
            ("private", "creator_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "manager")).or(membership(("t", "owner_organisation_id"))))
        .take()
}

fn run_field(key: &'static str) -> Expr {
    Func::cust("jsonb_extract_path_text")
        .arg(Expr::col(("d", "payload")))
        .arg("run")
        .arg(key)
        .into()
}

fn rows() -> SelectStatement {
    let no_enquiry = Expr::col(("d", "enquiry_id")).is_null();
    let next = Expr::col(("d", "next_action"));
    let editing = Expr::col(("d", "state"))
        .eq("editing")
        .and(Expr::col(("t", "archived_at")).is_null())
        .and(
            Expr::col(("t", "owner_organisation_id"))
                .cast_as("text")
                .eq(run_field("organisation_id")),
        )
        .and(membership(("t", "owner_organisation_id")));
    let created = Expr::col(("d", "state"))
        .eq("created")
        .and(next.clone().eq("course"))
        .and(membership(("r", "organisation_id")));
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "revision"),
            ("d", "updated_at"),
            ("d", "state"),
            ("d", "course_run_id"),
            ("d", "next_action"),
            ("d", "enquiry_id"),
            ("d", "enquiry_version"),
            ("d", "payload"),
        ])
        .expr_as(Expr::col(("t", "title")), "source_title")
        .expr_as(Expr::col(("rt", "title")), "course_title")
        .expr_as(Expr::col(("r", "organisation_id")), "course_organisation")
        .from_as(("private", "course_creator_drafts"), "d")
        .join_as(
            InnerJoin,
            ("private", "creator_actor"),
            "a",
            Expr::col(("a", "id")).equals(("d", "owner_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id"))
                .cast_as("text")
                .eq(run_field("template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("d", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_templates"),
            "rt",
            Expr::col(("rt", "id")).equals(("r", "template_id")),
        )
        .and_where(no_enquiry.clone().or(Expr::col(("a", "enquiries"))))
        .and_where(distinct(next, Expr::val("offer")).or(Expr::col(("a", "internal"))))
        .and_where(Expr::col(("a", "manager")).or(no_enquiry.and(editing.or(created))))
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    const EDIT: &str = "/rpc/course_creator_draft_action";
    let mut actors = Query::select();
    actors.expr(Expr::val(1)).from(("private", "creator_actor"));
    let edit = path().eq(EDIT).and(Expr::exists(actors.clone()));
    let scope = |field| scalar_field("creator_actor", field);
    let draft = Expr::col("owner_id")
        .eq(uid())
        .and(Expr::col("enquiry_id").is_null().or(scope("enquiries")))
        .and(distinct(Expr::col("next_action"), Expr::val("offer")).or(scope("internal")));
    let active = || Expr::col("archived_at").is_null();
    let visible = |relation| active().and(member("id", relation, "id"));
    let own = Expr::col("user_id")
        .eq(uid())
        .and(Expr::col("removed_at").is_null());
    c.install_built(
        "creator_edit_",
        edit,
        &[
            (
                "drafts",
                "id,owner_id,revision,payload,updated_at,state,course_run_id,\
                next_action,enquiry_id,enquiry_version",
                "private.course_creator_drafts",
                draft,
                "select,insert(id,owner_id,payload,enquiry_id,enquiry_version),\
                update(payload,state,revision,updated_at,\
                course_run_id,next_action)",
            ),
            (
                "members",
                "user_id,organisation_id",
                "public.client_organisation_memberships",
                own,
                "select,update(user_id)",
            ),
            (
                "companies",
                "id",
                "public.organisations",
                visible("editor_companies"),
                "select,update(id)",
            ),
            (
                "templates",
                "id,owner_organisation_id",
                "public.course_templates",
                visible("editor_templates"),
                "select,update(id)",
            ),
        ],
    )?;
    let operational = path()
        .is_in(["/rpc/save_training_operational_preset", EDIT])
        .and(Expr::exists(
            actors
                .and_where(Expr::col("manager"))
                .and_where(Expr::col("internal"))
                .take(),
        ));
    let company = active().and(
        Expr::col("id")
            .cast_as("text")
            .eq(setting("luminovia.preset_org")),
    );
    let target = || member("organisation_id", "operational_company", "id");
    let run = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_runs"), "r")
        .and_where(Expr::col(("r", "id")).equals("run_id"))
        .and_where(target())
        .and_where(active())
        .and_where(Expr::col(("r", "published")).not())
        .take();
    let workspace = member("contact_id", "operational_contacts", "id").and(Expr::exists(run));
    c.install_built(
        "operational_",
        operational,
        &[
            (
                "company",
                "id",
                "public.organisations",
                company,
                "select,update(id)",
            ),
            (
                "presets",
                "id,organisation_id,name,revision,config,archived_at",
                "private.training_operational_presets",
                target(),
                "select,insert(organisation_id,name,config),update(name,config,\
                revision,archived_at)",
            ),
            (
                "contacts",
                "id,organisation_id",
                "public.organisation_contacts",
                active().and(target()),
                "select,update(id)",
            ),
            (
                "workspace",
                "run_id,contact_id,version",
                "private.course_workspace_settings",
                workspace,
                "insert",
            ),
        ],
    )?;
    let copy = path()
        .eq("/rpc/duplicate_course_template")
        .and(scope("manager"));
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").eq("course.template.duplicated"));
    c.install_built(
        "creator_copy_",
        copy,
        &[
            (
                "templates",
                "id,title,description,syllabus,prerequisites,building_block_id,\
                building_block_source_id,owner_organisation_id,\
                exam_required",
                "public.course_templates",
                Expr::val(true),
                "select,insert,update(id)",
            ),
            (
                "topics",
                "template_id,topic_id",
                "public.course_template_topics",
                Expr::val(true),
                "select,insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )
}

#[test]
fn both_draft_paths_keep_null_actions_and_restrict_offers() {
    let read = rows().to_string(sea_query::PostgresQueryBuilder);
    assert!(read.contains(r#""a"."id" = "d"."owner_id""#));
    assert!(read.contains(r#""d"."next_action" IS DISTINCT FROM 'offer'"#));
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("writer"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let write = sql
        .split_once("view private.creator_edit_drafts ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(write.contains(r#""owner_id" = (SELECT auth.uid())"#));
    assert!(write.contains(r#""next_action" IS DISTINCT FROM 'offer'"#));
    assert!(write.contains(r#"SELECT "internal" FROM "private"."creator_actor""#));
}
