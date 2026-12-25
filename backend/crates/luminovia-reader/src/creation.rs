//! Draft sources and job creation share the same active lecturer criteria.
use super::{
    Projection,
    commands::{Commands, member, path, scalar_field, uid},
    reader_scope::{grant, lecturer},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("creation_source", source()),
    built_view!("creation_topics", topics()),
    built_view!("creation_times", times()),
];
fn manager() -> Expr {
    scalar_field("market_actor", "manager")
}

fn eligible() -> Expr {
    Expr::col(("p", "active")).and(lecturer(("p", "id")))
}

fn source() -> SelectStatement {
    let roster = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_lecturers"), "l")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("l", "lecturer_id")),
        )
        .and_where(eligible())
        .and_where(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
        .take();
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "template_id"),
            ("t", "building_block_id"),
            ("t", "building_block_source_id"),
            ("t", "title"),
            ("t", "description"),
            ("t", "syllabus"),
            ("t", "prerequisites"),
            ("r", "organisation_id"),
        ])
        .expr_as(Expr::col(("o", "name")), "customer_name")
        .columns([
            ("r", "delivery_type"),
            ("r", "venue"),
            ("r", "time_zone"),
            ("r", "own_lecturers_only"),
        ])
        .expr_as(Expr::exists(roster), "roster")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::col(("t", "archived_at")).is_null())
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(manager())
        .and_where(grant("courses.manage"))
        .take()
}

fn topics() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("t", "topic_id")])
        .from_as(("private", "creation_source"), "s")
        .join_as(
            InnerJoin,
            ("public", "course_template_topics"),
            "t",
            Expr::col(("t", "template_id")).equals(("s", "template_id")),
        )
        .take()
}

fn times() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "course_run_id"),
            ("t", "starts_at"),
            ("t", "ends_at"),
        ])
        .from_as(("public", "course_sessions"), "t")
        .join_as(
            InnerJoin,
            ("private", "creation_source"),
            "s",
            Expr::col(("s", "id")).equals(("t", "course_run_id")),
        )
        .take()
}

const DRAFT: &str = "/rpc/training_offer_creator_draft_action";
const PRESET: &str = "/rpc/create_training_offer_from_preset";
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let own_draft = Expr::col("owner_id").eq(uid()).and(
        Expr::col("course_run_id")
            .is_null()
            .or(grant("courses.manage")),
    );
    c.install_built(
        "creator_",
        manager().and(path().eq(DRAFT)),
        &[(
            "drafts",
            "id,owner_id,course_run_id,state,revision,payload,job_id,\
                confirmation_hash,updated_at",
            "private.training_offer_creator_drafts",
            own_draft,
            "select,insert(id,owner_id,course_run_id,payload),update(state,\
                revision,payload,job_id,confirmation_hash,\
                updated_at)",
        )],
    )?;
    let access = manager().and(path().is_in([
        DRAFT,
        "/rpc/create_job",
        "/rpc/create_capacity_job",
        "/rpc/create_commission_job",
        "/rpc/publish_client_request",
        "/rpc/create_course_run_job",
        PRESET,
    ]));
    let current = || Expr::col("archived_at").is_null();
    let job = || member("job_id", "create_job_jobs", "id");
    let actor = || Expr::col("actor_id").eq(uid());
    let own_job = Expr::col("created_by")
        .eq(uid())
        .and(Expr::col("status").is_in(["draft", "published"]));
    let roster = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "profiles"), "p")
            .and_where(eligible())
            .and_where(Expr::col(("p", "id")).equals(("company_lecturers", "lecturer_id")))
            .take(),
    );
    let audit = actor().and(Expr::col("action").is_in([
        "client.request_submitted",
        "client.request_published",
        "course.run_offer_created",
        "job.created.draft",
        "job.created.published",
        "job.capacity_created",
    ]));
    c.install_built(
        "create_job_",
        access,
        &[
            (
                "companies",
                "id,name,time_zone",
                "public.organisations",
                current(),
                "select,insert,update(id)",
            ),
            (
                "templates",
                "id,title,description,owner_organisation_id",
                "public.course_templates",
                current(),
                "select,insert,update(id)",
            ),
            (
                "runs",
                "id,organisation_id,template_id,time_zone,delivery_type,venue,\
                published,own_lecturers_only,creation_origin",
                "public.course_runs",
                current(),
                "select,insert,update(id)",
            ),
            (
                "courses",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                Expr::val(true),
                "select,insert(course_run_id,starts_at,ends_at),update(id)",
            ),
            (
                "drafts",
                "id,course_run_id",
                "public.jobs",
                Expr::col("status").eq("draft"),
                "select",
            ),
            (
                "jobs",
                "id,course_run_id,title,description,customer_name,delivery_type,\
                location,time_zone,status,amount,currency,rate_unit,\
                total_amount,terms,requires_contract,claim_deadline,\
                created_by,capacity,capacity_basis,company_internal,\
                terms_version,lifecycle_version",
                "public.jobs",
                own_job,
                "select,insert,update(capacity,status,lifecycle_version)",
            ),
            (
                "sessions",
                "job_id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                job(),
                "insert",
            ),
            (
                "requirements",
                "job_id,topic_id",
                "public.job_requirements",
                job(),
                "insert",
            ),
            (
                "topics",
                "template_id,topic_id",
                "public.course_template_topics",
                Expr::val(true),
                "insert",
            ),
            ("known", "id", "public.topics", Expr::val(true), "select"),
            (
                "roster",
                "organisation_id,lecturer_id",
                "private.company_lecturers",
                roster,
                "select",
            ),
            (
                "requests",
                "id,requested_by,client_id,organisation_id,payload,job_id,status,\
                created_at,published_platform_percent,\
                creation_options,publication_options",
                "private.client_course_requests",
                Expr::col("requested_by").eq(uid()),
                "select,insert,update(job_id,status,published_platform_percent,\
                publication_options)",
            ),
            (
                "links",
                "actor_id,client_id,course_run_id,parameters,job_id",
                "private.course_run_job_requests",
                actor(),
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
    )?;
    let commercial = manager()
        .and(scalar_field("pricing_capabilities", "gross"))
        .and(path().is_in([PRESET, DRAFT]));
    c.install_built(
        "create_job_",
        commercial,
        &[
            (
                "presets",
                "id,organisation_id,currency,revision,configuration",
                "private.training_commercial_presets",
                current(),
                "select,update(id)",
            ),
            (
                "sources",
                "job_id,training_creation_preset",
                "private.job_commission_offers",
                job(),
                "select,update(training_creation_preset)",
            ),
        ],
    )
}

#[test]
fn commercial_presets_require_both_permissions_and_a_preset_route() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("writer"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let view = sql
        .split_once("view private.create_job_presets ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0;
    assert!(view.contains(r#"(SELECT "manager" FROM "private"."market_actor") AND (SELECT "gross" FROM "private"."pricing_capabilities")"#));
    assert!(view.contains(&format!("IN ('{PRESET}', '{DRAFT}')")));
    assert!(view.contains(r#""archived_at" IS NULL"#));
}
