//! Preserve the distinction between the caller and the lecturer selected by a manager.
use crate::{commands::path, reader_scope::lecturer};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType, WithClause,
};

fn visible(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field)).in_subquery(
        Query::select()
            .column("id")
            .from(("private", "reader_visible_jobs"))
            .take(),
    )
}

fn selected_teacher() -> SelectStatement {
    let selected = Query::select()
        .column("teacher")
        .from(("private", "allocation_scope"))
        .and_where(Expr::col("offer").equals(("j", "id")))
        .take();
    let assigning =
        Expr::col(("a", "manager")).and(path().eq("/rpc/confirm_training_block_assignment"));
    Query::select()
        .expr_as(
            Expr::case(assigning, Expr::from(selected)).finally(Expr::col(("a", "id"))),
            "teacher_id",
        )
        .take()
}

fn invitation() -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", "job_publication_invitees"), "v")
        .and_where(Expr::col(("v", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("v", "lecturer_id")).equals(("focus", "teacher_id")))
        .and_where(Expr::col(("v", "cancelled_at")).is_null())
        .take()
}

fn publication_hold() -> Expr {
    let open = Expr::from(Func::cust("pg_catalog.statement_timestamp"))
        .lt(Expr::col(("plan", "selection_ends_at")));
    let invitation = invitation().and_where(open.clone()).take();
    let audience = Expr::col(("plan", "audience"));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "job_publication_plans"), "plan")
            .and_where(Expr::col(("plan", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("plan", "state")).is_in(["active", "expired"]))
            .and_where(
                audience
                    .clone()
                    .eq("selected")
                    .or(audience.eq("priority").and(open)),
            )
            .and_where(Expr::exists(invitation).not())
            .take(),
    )
}

fn unblocked() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_unblocked_jobs"))
            .and_where(Expr::col("id").equals(("j", "id")))
            .take(),
    )
}

fn restricted() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "allocation_restrictions"))
            .take(),
    )
}

fn confirmed() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).equals(("focus", "teacher_id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    )
}

fn company_teacher() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturers"), "cp")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("cp", "lecturer_id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(lecturer(("p", "id")))
            .and_where(Expr::col(("cp", "organisation_id")).equals(("run", "organisation_id")))
            .and_where(Expr::col(("cp", "lecturer_id")).equals(("focus", "teacher_id")))
            .take(),
    )
}

fn own() -> Expr {
    Expr::col(("focus", "teacher_id")).equals(("a", "id"))
}

fn eligibility() -> Expr {
    let audience = Expr::col(("j", "company_internal"))
        .or(Expr::col(("run", "own_lecturers_only")))
        .not()
        .or(company_teacher());
    let eligible = restricted()
        .not()
        .and(confirmed().or(audience.and(publication_hold().not())));
    Expr::case(own(), unblocked()).finally(eligible).into()
}

fn target() -> SelectStatement {
    Query::select()
        .from_as(("private", "block_actor"), "a")
        .join_as(
            InnerJoin,
            ("private", "training_block_imports"),
            "b",
            Expr::col(("b", "job_id")).equals(("a", "target")),
        )
        .take()
}

fn offer_scope() -> SelectStatement {
    target()
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("b", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "run",
            Expr::col(("run", "id")).equals(("b", "course_run_id")),
        )
        .join_lateral(InnerJoin, selected_teacher(), "focus", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "training_module_qualifications"),
            "q",
            Expr::col(("q", "organisation_id"))
                .equals(("b", "organisation_id"))
                .and(Expr::col(("q", "module_key")).equals(("b", "module_key")))
                .and(Expr::col(("q", "lecturer_id")).equals(("focus", "teacher_id"))),
        )
        .and_where(Expr::col(("focus", "teacher_id")).is_not_null())
        .and_where(
            Expr::col(("a", "manager")).or(Expr::col(("a", "teacher")).and(visible("j", "id"))),
        )
        .take()
}

pub(super) fn block_offer_slots() -> SelectStatement {
    let offer = offer_scope()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "status"),
            ("b", "authorized_publication"),
            ("j", "claim_deadline"),
            ("b", "provisional"),
        ])
        .expr_as(Expr::col(("q", "state")), "qualification")
        .expr_as(eligibility(), "allowed")
        .take();
    // Resolve eligibility once, even when the offer has many sessions.
    let cte = CommonTableExpression::new()
        .table_name("offer")
        .materialized(true)
        .query(offer)
        .to_owned();
    Query::select()
        .columns([
            ("o", "job_id"),
            ("o", "status"),
            ("o", "authorized_publication"),
            ("o", "claim_deadline"),
            ("o", "provisional"),
            ("o", "qualification"),
            ("o", "allowed"),
            ("s", "starts_at"),
        ])
        .from_as("offer", "o")
        .join_as(
            LeftJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("o", "job_id")),
        )
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}

pub(super) fn block_offer_facts() -> SelectStatement {
    let offer = offer_scope()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "status"),
            ("b", "authorized_publication"),
            ("j", "claim_deadline"),
            ("b", "provisional"),
        ])
        .expr_as(Expr::col(("q", "state")), "qualification")
        .expr_as(own(), "own")
        .expr_as(unblocked(), "unblocked")
        .expr_as(restricted(), "restricted")
        .expr_as(confirmed(), "confirmed")
        .columns([("j", "company_internal"), ("run", "own_lecturers_only")])
        .expr_as(company_teacher(), "company_teacher")
        .expr_as(Expr::col(("plan", "state")), "plan_state")
        .columns([("plan", "audience"), ("plan", "selection_ends_at")])
        .expr_as(Expr::exists(invitation()), "invited")
        .join_as(
            LeftJoin,
            ("private", "job_publication_plans"),
            "plan",
            Expr::col(("plan", "job_id")).equals(("j", "id")),
        )
        .take();
    let cte = CommonTableExpression::new()
        .table_name("offer")
        .materialized(true)
        .query(offer)
        .to_owned();
    Query::select()
        .columns([
            ("o", "job_id"),
            ("o", "status"),
            ("o", "authorized_publication"),
            ("o", "claim_deadline"),
            ("s", "starts_at"),
            ("o", "provisional"),
            ("o", "qualification"),
            ("o", "own"),
            ("o", "unblocked"),
            ("o", "restricted"),
            ("o", "confirmed"),
            ("o", "company_internal"),
            ("o", "own_lecturers_only"),
            ("o", "company_teacher"),
            ("o", "plan_state"),
            ("o", "audience"),
            ("o", "selection_ends_at"),
            ("o", "invited"),
        ])
        .from_as("offer", "o")
        .join_as(
            LeftJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("o", "job_id")),
        )
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}

pub(super) fn block_prior_windows() -> SelectStatement {
    let reserved = Query::select()
        .expr(1)
        .from_as(("private", "training_block_responses"), "z")
        .and_where(Expr::col(("z", "job_id")).equals(("x", "job_id")))
        .and_where(Expr::col(("z", "lecturer_id")).equals(("a", "id")))
        .and_where(Expr::col(("z", "response")).eq("reserved"))
        .take();
    let prior = target()
        .column(("b", "job_id"))
        .expr_as(Expr::col(("j", "id")), "prior_id")
        .expr_as(Expr::col(("a", "id")), "actor")
        .columns([
            ("j", "status"),
            ("x", "authorized_publication"),
            ("j", "claim_deadline"),
        ])
        .expr_as(Expr::exists(reserved), "reserved")
        .join_as(
            InnerJoin,
            ("private", "training_block_imports"),
            "x",
            Expr::col(("x", "organisation_id"))
                .equals(("b", "organisation_id"))
                .and(Expr::col(("x", "module_key")).equals(("b", "module_key")))
                .and(Expr::col(("x", "job_id")).ne(Expr::col(("b", "job_id")))),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("x", "job_id")),
        )
        .and_where(Expr::col(("a", "teacher")))
        .and_where(path().eq("/rpc/respond_to_training_block"))
        .and_where(visible("b", "job_id"))
        .take();
    let cte = CommonTableExpression::new()
        .table_name("prior")
        .query(prior)
        .to_owned();
    let window = |assigned: bool, field: &'static str| {
        Query::select()
            .columns([
                ("p", "job_id"),
                ("p", "status"),
                ("p", "authorized_publication"),
                ("p", "claim_deadline"),
            ])
            .expr_as(Expr::val(assigned), "assigned")
            .expr_as(Expr::col(("s", field)), "boundary")
            .from_as("prior", "p")
            .take()
    };
    let assignments = window(true, "ends_at")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("p", "prior_id"))
                .and(Expr::col(("c", "lecturer_id")).equals(("p", "actor"))),
        )
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take();
    window(false, "starts_at")
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("p", "prior_id")),
        )
        .and_where(Expr::col(("p", "reserved")))
        .union(UnionType::All, assignments)
        .with_cte(WithClause::new().cte(cte).to_owned())
        .take()
}

#[test]
fn offer_scope_preserves_selected_teacher_and_separate_window_boundaries() {
    use sea_query::PostgresQueryBuilder;
    let offer = block_offer_slots().to_string(PostgresQueryBuilder);
    assert!(offer.contains("MATERIALIZED"));
    assert!(offer.contains("/rpc/confirm_training_block_assignment"));
    assert!(offer.contains(r#""v"."lecturer_id" = "focus"."teacher_id""#));
    assert!(offer.contains(r#""v"."cancelled_at" IS NULL"#));
    let prior = block_prior_windows().to_string(PostgresQueryBuilder);
    assert!(prior.contains(" UNION ALL "));
    assert!(prior.contains(r#"FALSE AS "assigned", "s"."starts_at" AS "boundary""#));
    assert!(prior.contains(r#"TRUE AS "assigned", "s"."ends_at" AS "boundary""#));
    assert!(prior.contains(r#""s"."released_at" IS NULL"#));
}

#[test]
fn offer_facts_keep_focus_and_project_publication_without_deciding_it() {
    use sea_query::PostgresQueryBuilder;
    let facts = block_offer_facts().to_string(PostgresQueryBuilder);
    assert!(facts.contains("MATERIALIZED"));
    assert!(facts.contains(r#"FROM "offer" AS "o" LEFT JOIN "public"."job_sessions""#));
    assert!(facts.contains(r#"LEFT JOIN "private"."job_publication_plans" AS "plan""#));
    assert!(facts.contains(r#"LEFT JOIN "public"."job_sessions" AS "s""#));
    assert!(facts.contains(r#""focus"."teacher_id" IS NOT NULL"#));
    assert!(facts.contains(r#""v"."lecturer_id" = "focus"."teacher_id""#));
    assert!(facts.contains(r#""v"."cancelled_at" IS NULL"#));
    assert!(facts.contains(r#""plan"."state" AS "plan_state""#));
    assert!(facts.contains(r#""plan"."selection_ends_at""#));
    assert!(!facts.contains("statement_timestamp"));
    assert!(!facts.contains(r#"AS "allowed""#));
}
