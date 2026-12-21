//! SeaQuery builders and static DDL helpers for the native notice policy views
//! and trigger guards.
use crate::commands::{optional_setting, setting, setting_uuid};
use crate::trigger_verification::role_check;
use luminovia_backend::invoice_repository::notice_policy::{
    LearningPreference, calendar_signature,
};
use sea_query::{
    Asterisk, BinOper, CommonTableExpression, Expr, ExprTrait, Func, JoinType,
    PostgresQueryBuilder, Query, SelectStatement, UnionType, WithClause,
    extension::postgres::{PgBinOper, PgFunc},
};
use std::io::{self, Write};

fn exists_one(
    schema: &'static str,
    table: &'static str,
    alias: &'static str,
    filter: Expr,
) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .and_where(filter)
            .take(),
    )
}

fn setting_uuid_array(name: &'static str) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.string_to_array")
            .arg(setting(name))
            .arg(","),
    )
    .cast_as("uuid[]")
}

fn np_job_ids() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "np_job"))
        .take()
}

fn non_offer_job() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "np_job"))
            .and_where(Expr::col("kind").ne("course_offer_published"))
            .take(),
    )
}

fn selected() -> SelectStatement {
    let published_jobs = Query::select()
        .column("job_id")
        .from(("private", "notification_published_jobs"))
        .take();
    let filter_resource = setting_uuid("luminovia.filter_resource");
    Query::select()
        .expr_as(Expr::col("person"), "user_id")
        .expr_as(setting("luminovia.filter_kind"), "kind")
        .expr_as(filter_resource.clone(), "resource_id")
        .from_function(
            Func::cust("pg_catalog.unnest").arg(setting_uuid_array("luminovia.filter_selected")),
            "person",
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq("authenticated"))
        .and_where(setting("request.method").eq("POST"))
        .and_where(setting("luminovia.filter_stage").eq("insert"))
        .and_where(setting("luminovia.filter_origin").eq("published"))
        .and_where(setting("luminovia.filter_kind").is_in([
            "job_matching",
            "job_reopened",
            "course_offer_published",
        ]))
        .and_where(
            filter_resource
                .clone()
                .eq(setting_uuid("luminovia.published_job")),
        )
        .and_where(filter_resource.in_subquery(published_jobs))
        .take()
}

fn context() -> SelectStatement {
    Query::select()
        .expr_as(setting("luminovia.filter_origin"), "origin")
        .expr_as(setting("luminovia.filter_kind"), "kind")
        .expr_as(setting_uuid("luminovia.filter_resource"), "resource_id")
        .expr_as(setting_uuid_array("luminovia.filter_targets"), "targets")
        .and_where(Expr::custom_keyword("CURRENT_USER").eq("authenticated"))
        .and_where(setting("request.method").eq("POST"))
        .and_where(setting("luminovia.filter_stage").eq("select"))
        .take()
}

fn chat() -> SelectStatement {
    let authored = Query::select()
        .column("id")
        .from(("private", "chat_write_authored_message"))
        .take();
    Query::select()
        .column(("p", "user_id"))
        .expr_as(Expr::col(("p", "chat")), "enabled")
        .columns([("m", "muted"), ("m", "explicit_mention")])
        .from_as(("private", "np_context"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "chat_write_notification_targets"),
            "m",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notification_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("m", "user_id")),
        )
        .and_where(Expr::col(("a", "origin")).eq("chat"))
        .and_where(Expr::col(("a", "kind")).eq("chat_message"))
        .and_where(Expr::col(("a", "resource_id")).in_subquery(authored))
        .and_where(
            Expr::col(("m", "muted"))
                .not()
                .or(Expr::col(("m", "explicit_mention"))),
        )
        .take()
}

fn forum() -> SelectStatement {
    Query::select()
        .column(("p", "user_id"))
        .expr_as(Expr::col(("p", "forum")), "enabled")
        .from_as(("private", "np_context"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "forum_recipients"),
            "r",
            Expr::col(("r", "thread_id")).equals(("a", "resource_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notification_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("r", "user_id")),
        )
        .and_where(Expr::col(("a", "origin")).eq("forum"))
        .and_where(Expr::col(("a", "kind")).eq("forum_reply"))
        .take()
}

fn job() -> SelectStatement {
    let lifecycle_offer = Query::select()
        .column("id")
        .from(("private", "lifecycle_offer"))
        .take();
    let release_target = Query::select()
        .column("job_id")
        .from(("private", "release_target"))
        .take();
    let published_jobs = Query::select()
        .column("job_id")
        .from(("private", "notification_published_jobs"))
        .take();
    let reopened = Expr::col(("a", "kind")).eq("job_reopened").and(
        Expr::col(("a", "origin"))
            .eq("lifecycle")
            .and(Expr::col(("j", "id")).in_subquery(lifecycle_offer))
            .or(Expr::col(("a", "origin"))
                .eq("release")
                .and(Expr::col(("j", "id")).in_subquery(release_target))),
    );
    let published = Expr::col(("a", "kind"))
        .is_in(["job_matching", "job_reopened", "course_offer_published"])
        .and(Expr::col(("a", "origin")).eq("published"))
        .and(Expr::col(("j", "id")).eq(setting_uuid("luminovia.published_job")))
        .and(Expr::col(("j", "id")).in_subquery(published_jobs));
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "claim_deadline"),
            ("j", "created_by"),
            ("j", "capacity"),
            ("j", "requires_contract"),
        ])
        .expr_as(Expr::col(("r", "id")), "course_run_id")
        .columns([
            ("j", "company_internal"),
            ("r", "own_lecturers_only"),
            ("r", "organisation_id"),
            ("r", "teaching_language"),
            ("j", "delivery_type"),
            ("j", "rate_unit"),
            ("j", "time_zone"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("o", "pricing_mode"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "training_components"),
        ])
        .expr_as(Expr::col(("p", "state")), "audience_state")
        .columns([
            ("p", "audience"),
            ("p", "selection_ends_at"),
            ("a", "origin"),
            ("a", "targets"),
            ("a", "kind"),
        ])
        .from_as(("private", "np_context"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "resource_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("a", "kind")).ne("course_offer_published")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_publication_plans"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .and_where(reopened.or(published))
        .take()
}

fn slots() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("private", "np_job"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_session_id"))
                .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("c", "id")),
        )
        .take()
}

fn confirmed() -> SelectStatement {
    Query::select()
        .column("lecturer_id")
        .from(("public", "job_claims"))
        .and_where(Expr::col("job_id").in_subquery(np_job_ids()))
        .and_where(Expr::col("status").eq("confirmed"))
        .take()
}

fn subjects() -> SelectStatement {
    Query::select()
        .column("topic_id")
        .from(("public", "job_requirements"))
        .and_where(Expr::col("job_id").in_subquery(np_job_ids()))
        .take()
}

fn people() -> SelectStatement {
    let mut ancestry_base = np_job_ids();
    let ancestry_step = Query::select()
        .column(("c", "job_id"))
        .from_as("ancestry", "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "emergency_assignment_days"),
            "e",
            Expr::col(("e", "job_id")).equals(("a", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "source_claim_id")),
        )
        .take();
    let mut ancestry = CommonTableExpression::new()
        .table_name("ancestry")
        .query(
            ancestry_base
                .union(UnionType::Distinct, ancestry_step)
                .take(),
        )
        .to_owned();
    ancestry.columns(["job_id"]);

    let mut company_links = Query::select()
        .column("organisation_id")
        .from(("private", "reader_job_links"))
        .and_where(Expr::col("job_id").in_subquery(np_job_ids()))
        .take();
    let company_requests = Query::select()
        .column("organisation_id")
        .from(("private", "client_course_requests"))
        .and_where(
            Expr::col("job_id")
                .in_subquery(Query::select().column("job_id").from("ancestry").take()),
        )
        .take();
    let companies_cte = CommonTableExpression::new()
        .table_name("companies")
        .query(
            company_links
                .union(UnionType::Distinct, company_requests)
                .take(),
        )
        .to_owned();

    let company_ids = Query::select()
        .column("organisation_id")
        .from("companies")
        .take();
    let senior = exists_one(
        "public",
        "user_roles",
        "ur",
        Expr::col(("ur", "user_id"))
            .equals(("p", "id"))
            .and(Expr::col(("ur", "role")).eq("senior_lecturer")),
    );
    let exempt = exists_one(
        "private",
        "lecturer_takeover_exemptions",
        "lte",
        Expr::col(("lte", "lecturer_id")).equals(("p", "id")),
    );
    let member = exists_one(
        "private",
        "company_lecturers",
        "cl",
        Expr::col(("cl", "lecturer_id"))
            .equals(("p", "id"))
            .and(Expr::col(("cl", "organisation_id")).equals(("j", "organisation_id"))),
    );
    let direct = exists_one(
        "private",
        "course_json_staffing_context",
        "x",
        Expr::col(("x", "transaction_id"))
            .eq(Func::cust("pg_catalog.pg_current_xact_id_if_assigned"))
            .and(Expr::col(("x", "course_run_id")).equals(("j", "course_run_id")))
            .and(Expr::col(("x", "lecturer_id")).equals(("p", "id"))),
    );
    let blocked = exists_one(
        "private",
        "company_lecturer_blocks",
        "b",
        Expr::col(("b", "lecturer_id"))
            .equals(("p", "id"))
            .and(Expr::col(("b", "blocked")))
            .and(Expr::col(("b", "organisation_id")).in_subquery(company_ids)),
    );
    let invited = exists_one(
        "private",
        "job_publication_invitees",
        "i",
        Expr::col(("i", "lecturer_id"))
            .equals(("p", "id"))
            .and(Expr::col(("i", "job_id")).equals(("j", "id")))
            .and(Expr::col(("i", "cancelled_at")).is_null()),
    );
    let cv_doc = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
            )
            .and_where(Expr::col(("d", "owner_id")).equals(("p", "id")))
            .and_where(Expr::col(("d", "kind")).eq("cv"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .take(),
    );
    let cv = Expr::col(("n", "job_updates"))
        .and(Expr::col(("j", "kind")).ne("course_offer_published"))
        .and(cv_doc);

    let lecturer_role = exists_one(
        "public",
        "user_roles",
        "ur",
        Expr::col(("ur", "user_id"))
            .equals(("p", "id"))
            .and(Expr::col(("ur", "role")).is_in(["lecturer", "senior_lecturer"])),
    );
    let cancelled_claim = exists_one(
        "public",
        "job_claims",
        "c",
        Expr::col(("c", "job_id"))
            .equals(("j", "id"))
            .and(Expr::col(("c", "lecturer_id")).equals(("p", "id")))
            .and(Expr::col(("c", "status")).eq("cancelled")),
    );

    Query::select()
        .columns([("p", "id"), ("n", "job_updates")])
        .expr_as(senior, "senior")
        .expr_as(exempt, "exempt")
        .expr_as(member, "member")
        .expr_as(direct, "direct")
        .expr_as(blocked, "blocked")
        .expr_as(invited, "invited")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
            ("j", "teaching_language"),
        ])
        .expr_as(Expr::col(("m", "teaching_languages")), "languages")
        .expr_as(Expr::col(("q", "teaching_languages")), "required")
        .expr_as(
            Expr::col(("q", "qualification_topics")).cast_as("text[]"),
            "qualifications",
        )
        .expr_as(Expr::col(("q", "document_evidence_required")), "evidence")
        .expr_as(cv, "cv")
        .from_as(("private", "np_job"), "j")
        .join_as(
            JoinType::CrossJoin,
            ("public", "profiles"),
            "p",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "notification_preferences"),
            "n",
            Expr::col(("n", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("n", "job_updates")))
                .and(Expr::col(("j", "kind")).ne("course_offer_published")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "m",
            Expr::col(("m", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_matching_requirements"),
            "q",
            Expr::col(("q", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(lecturer_role)
        .and_where(
            Expr::col(("j", "origin"))
                .eq("published")
                .or(Expr::col(("p", "id")).eq(PgFunc::any(Expr::col(("j", "targets"))))),
        )
        .and_where(
            Expr::col(("j", "origin"))
                .ne("lifecycle")
                .or(cancelled_claim),
        )
        .with_cte(
            WithClause::new()
                .recursive(true)
                .cte(ancestry)
                .cte(companies_cte)
                .to_owned(),
        )
        .take()
}

fn credentials() -> SelectStatement {
    let people_updates = Query::select()
        .column("id")
        .from(("private", "np_people"))
        .and_where(Expr::col("job_updates"))
        .take();
    let evidence = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "qualification_states"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "qualification_events"),
                "a",
                Expr::col(("a", "user_id"))
                    .equals(("s", "user_id"))
                    .and(Expr::col(("a", "topic_id")).equals(("s", "topic_id")))
                    .and(Expr::col(("a", "version")).equals(("s", "version")))
                    .and(Expr::col(("a", "evidence_id")).equals(("s", "evidence_id")))
                    .and(Expr::col(("a", "action")).eq("attest"))
                    .and(Expr::col(("a", "verified")))
                    .and(Expr::col(("a", "basis")).eq("document_evidence")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "qualification_evidence"),
                "e",
                Expr::col(("e", "id"))
                    .equals(("s", "evidence_id"))
                    .and(Expr::col(("e", "withdrawn_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("e", "document_version_id"))
                    .and(Expr::col(("v", "status")).eq("clean"))
                    .and(Expr::col(("v", "sha256")).equals(("e", "sha256"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null())
                    .and(Expr::col(("d", "owner_id")).equals(("t", "user_id")))
                    .and(Expr::col(("d", "kind")).eq("certificate"))
                    .and(Expr::col(("d", "scope")).eq("personal")),
            )
            .and_where(Expr::col(("s", "user_id")).equals(("t", "user_id")))
            .and_where(Expr::col(("s", "topic_id")).equals(("t", "topic_id")))
            .take(),
    );
    Query::select()
        .columns([
            ("t", "user_id"),
            ("t", "topic_id"),
            ("t", "verified"),
            ("t", "valid_until"),
        ])
        .expr_as(evidence, "evidence")
        .from_as(("public", "lecturer_topics"), "t")
        .and_where(Expr::col(("t", "user_id")).in_subquery(people_updates))
        .take()
}

fn contracts() -> SelectStatement {
    let eligible = Query::select()
        .column("id")
        .from(("private", "np_people"))
        .and_where(Expr::col("job_updates"))
        .and_where(Expr::col("cv"))
        .and_where(Expr::col("exempt").not())
        .take();
    Query::select()
        .columns([
            "id",
            "user_id",
            "parent_contract_id",
            "version",
            "status",
            "effective_from",
            "expires_at",
            "revoked_at",
        ])
        .from(("public", "contracts"))
        .and_where(Expr::col("user_id").in_subquery(eligible))
        .and_where(non_offer_job())
        .take()
}

fn cte(name: &'static str, query: SelectStatement, materialized: bool) -> CommonTableExpression {
    let mut node = CommonTableExpression::new();
    node.table_name(name).query(query);
    if materialized {
        node.materialized(true);
    }
    node
}

fn calendar_edges() -> SelectStatement {
    let calendar = calendar_signature();
    let slots_cte = cte(
        "slots",
        Query::select()
            .columns(["starts_at", "ends_at"])
            .from(("private", "np_slots"))
            .and_where(non_offer_job())
            .take(),
        true,
    );
    let requested_cte = cte(
        "requested",
        Query::select()
            .expr_as(
                optional_setting("luminovia.notice_start").cast_as("timestamptz"),
                "lo",
            )
            .expr_as(
                optional_setting("luminovia.notice_end").cast_as("timestamptz"),
                "hi",
            )
            .take(),
        false,
    );
    let bounds_cte = cte(
        "bounds",
        Query::select()
            .columns(["lo", "hi"])
            .from("requested")
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from("slots")
                    .and_where(Expr::col("starts_at").equals(("requested", "lo")))
                    .take(),
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from("slots")
                    .and_where(Expr::col("ends_at").equals(("requested", "hi")))
                    .take(),
            ))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from("slots")
                        .and_where(
                            Expr::col("starts_at")
                                .lt(Expr::col(("requested", "lo")))
                                .or(Expr::col("ends_at").gt(Expr::col(("requested", "hi")))),
                        )
                        .take(),
                )
                .not(),
            )
            .take(),
        true,
    );
    let people_cte = cte(
        "people",
        Query::select()
            .column("id")
            .from(("private", "np_people"))
            .and_where(Expr::col("job_updates"))
            .take(),
        true,
    );
    let mut slot_spans = Query::select()
        .expr_as(Expr::val(Option::<String>::None).cast_as("uuid"), "user_id")
        .columns(["starts_at", "ends_at"])
        .from("slots")
        .join(JoinType::CrossJoin, "bounds", Expr::val(true))
        .take();
    let bounded_span = |table: &'static str, user_col: &'static str, extra: Option<Expr>| {
        let mut q = Query::select();
        q.columns([("x", user_col), ("x", "starts_at"), ("x", "ends_at")])
            .from_as(("public", table), "x")
            .join_as(
                JoinType::InnerJoin,
                "people",
                "p",
                Expr::col(("p", "id")).equals(("x", user_col)),
            )
            .join_as(JoinType::CrossJoin, "bounds", "b", Expr::val(true));
        if let Some(filter) = extra {
            q.and_where(filter);
        }
        q.and_where(Expr::col(("x", "starts_at")).lt(Expr::col(("b", "hi"))))
            .and_where(Expr::col(("x", "ends_at")).gt(Expr::col(("b", "lo"))))
            .take()
    };
    let assignment_spans = bounded_span(
        "assignment_sessions",
        "lecturer_id",
        Some(Expr::col(("x", "released_at")).is_null()),
    );
    let personal_spans = bounded_span("personal_events", "user_id", None);
    let availability_spans = bounded_span(
        "lecturer_availability",
        "user_id",
        Some(Expr::col(("x", "kind")).eq("unavailable")),
    );
    let spans_cte = cte(
        "spans",
        slot_spans
            .union(UnionType::All, assignment_spans)
            .union(UnionType::All, personal_spans)
            .union(UnionType::All, availability_spans)
            .take(),
        false,
    );
    let edges = Query::select()
        .expr_as(Expr::val(true), "opening")
        .expr_as(Expr::col(("s", "starts_at")), "boundary_at")
        .union(
            UnionType::All,
            Query::select()
                .expr(Expr::val(false))
                .column(("s", "ends_at"))
                .take(),
        )
        .take();
    // Exact query guard: expose ordering alone, never event timestamps.
    let current_query = Expr::from(Func::cust("pg_catalog.current_query"))
        .binary(BinOper::Custom("COLLATE"), Expr::col("C"));
    Query::select()
        .column(("s", "user_id"))
        .columns([("e", "opening"), ("e", "boundary_at")])
        .from_as("spans", "s")
        .join_lateral(JoinType::InnerJoin, edges, "e", Expr::val(true))
        .and_where(current_query.eq(calendar))
        .with_cte(
            WithClause::new()
                .cte(slots_cte)
                .cte(requested_cte)
                .cte(bounds_cte)
                .cte(people_cte)
                .cte(spans_cte)
                .to_owned(),
        )
        .take()
}

fn learning_preference_view(
    preference: LearningPreference,
    column: &'static str,
    kinds: &[&'static str],
) -> SelectStatement {
    let mut query = Query::select();
    query
        .column(("p", "user_id"))
        .expr_as(Expr::col(("p", column)), "enabled")
        .from_as(("private", "np_context"), "a");
    let join_cond = Expr::col(("r", "resource_id"))
        .equals(("a", "resource_id"))
        .and(Expr::col(("r", "kind")).equals(("a", "kind")));
    match preference {
        LearningPreference::Chat => {
            query.join_as(
                JoinType::InnerJoin,
                ("private", "learning_notice_recipients_workspace"),
                "r",
                join_cond,
            );
        }
        LearningPreference::JobUpdates => {
            let recipients = Query::select()
                .columns(["user_id", "kind", "resource_id"])
                .from(("private", "learning_notice_recipients_workspace"))
                .union(
                    UnionType::All,
                    Query::select()
                        .columns(["user_id", "kind", "resource_id"])
                        .from(("private", "learning_notice_recipients_bank_quiz"))
                        .take(),
                )
                .take();
            query.join_subquery(JoinType::InnerJoin, recipients, "r", join_cond);
        }
    }
    query
        .join_as(
            JoinType::InnerJoin,
            ("private", "notification_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("r", "user_id")),
        )
        .and_where(Expr::col(("a", "origin")).eq("learning"))
        .and_where(Expr::col(("a", "kind")).is_in(kinds.iter().copied()))
        .take()
}

pub(super) fn view_queries() -> Vec<(String, SelectStatement)> {
    let mut views = vec![
        ("selected".to_owned(), selected()),
        ("context".to_owned(), context()),
        ("chat".to_owned(), chat()),
        ("forum".to_owned(), forum()),
        ("job".to_owned(), job()),
        ("slots".to_owned(), slots()),
        ("confirmed".to_owned(), confirmed()),
        ("subjects".to_owned(), subjects()),
        ("people".to_owned(), people()),
        ("credentials".to_owned(), credentials()),
        ("contracts".to_owned(), contracts()),
        ("calendar_edges".to_owned(), calendar_edges()),
    ];
    for preference in LearningPreference::ALL {
        let column = preference.column();
        views.push((
            format!("learning_{column}"),
            learning_preference_view(preference, column, preference.kinds()),
        ));
    }
    views
}

/// Render and emit a security-barrier notice policy view guarded by `session_user`.
pub(super) fn write_view(
    out: &mut impl Write,
    login: &str,
    name: &str,
    query: SelectStatement,
) -> io::Result<()> {
    let wrapped = Query::select()
        .column(Asterisk)
        .from_subquery(query, "facts")
        .and_where(Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")))
        .to_string(PostgresQueryBuilder);
    // View DDL and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        "create or replace view private.np_{name} with(security_barrier=true) as
        {wrapped};
        revoke all on private.np_{name} from public,anon,authenticated,service_role;
        grant select on private.np_{name} to authenticated;"
    )
}

pub(super) fn kind_list(kinds: impl Iterator<Item = &'static str>) -> String {
    kinds
        .map(|kind| format!("'{kind}'"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Verify and install a `public.notifications` BEFORE INSERT hook.
pub(super) fn write_hook(
    out: &mut impl Write,
    login: &str,
    name: &str,
    func: &str,
    condition: &str,
    reminders: &str,
    relay: &str,
) -> io::Result<()> {
    let shape = format!("CREATE TRIGGER {name} BEFORE INSERT ON public.notifications FOR EACH ROW");
    let trigger_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let comment = Func::cust("pg_catalog.obj_description")
        .arg(Expr::col(("t", "oid")))
        .arg("pg_trigger");
    let check = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(
            Expr::col(("t", "tgrelid")).eq(Expr::val("public.notifications").cast_as("regclass")),
        )
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Func::cust("pg_catalog.to_regprocedure").arg(format!("private.{func}()"))),
        )
        .and_where(
            Expr::from(trigger_def.clone())
                .eq(format!("{shape} EXECUTE FUNCTION private.{func}()"))
                .or(Expr::from(comment)
                    .is_in([
                        "Luminovia Rust channel split v1",
                        "Luminovia Rust notice policy v1",
                    ])
                    .and(Expr::from(
                        Func::cust("pg_catalog.starts_with")
                            .arg(trigger_def)
                            .arg(format!("{shape} WHEN ")),
                    ))),
        )
        .take();
    let verification = role_check(login, Expr::exists(check));
    // Trigger DDL, WHEN clause, and COMMENT statements cannot be expressed via sea-query.
    writeln!(
        out,
        r#"{verification};
create or replace trigger {name} before insert on public.notifications for each row
 when (not coalesce({relay} or session_user='{login}'::name and current_user='authenticated'
   and current_setting('request.method',true)='POST' and pg_trigger_depth()=0 and
    ({reminders}(current_setting('luminovia.filter_stage',true)='insert' and {condition}
      and new.kind=current_setting('luminovia.filter_kind',true)
      and new.resource_id::text=current_setting('luminovia.filter_resource',true)
      and new.user_id::text=any(string_to_array(current_setting('luminovia.filter_selected',true),',')))),false))
 execute function private.{func}();
comment on trigger {name} on public.notifications is 'Luminovia Rust notice policy v1';"#
    )
}

// Static trigger WHEN fragments evaluated per row inside `public.notifications` hooks.
pub(super) const JOBS_WHEN: &str = "((current_setting('luminovia.filter_origin',true) in ('lifecycle','release') and new.kind='job_reopened')
      or (current_setting('luminovia.filter_origin',true)='published'
          and new.kind in ('job_matching','job_reopened') and new.resource_id::text=current_setting('luminovia.published_job',true)))";

// Static reminder WHEN clause for `/rpc/refresh_my_notifications` inside `filter_optional_notification`.
pub(super) const REMINDERS_WHEN: &str = "(current_setting('request.path',true)='/rpc/refresh_my_notifications' and new.user_id=auth.uid()
        and new.kind in ('task_due','session_reminder','qualification_expiring','contract_expiring')) or ";

pub(super) fn optional_when(learning: &str) -> String {
    // Trigger WHEN predicates cannot be built with sea-query statements.
    format!(
        "({JOBS_WHEN}
      or (current_setting('luminovia.filter_origin',true)='chat' and new.kind='chat_message')
      or (current_setting('luminovia.filter_origin',true)='forum' and new.kind='forum_reply')
      or (current_setting('luminovia.filter_origin',true)='learning' and new.kind in
        ({learning})))"
    )
}
