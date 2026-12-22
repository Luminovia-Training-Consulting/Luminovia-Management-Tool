//! Writer-only facts on the specific authorized job, lecturer and request.
//! All admission decisions are in the claim command. No names or prices.
mod context {
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query,
        SelectStatement, WithClause,
    };

    mod ancestry {
        use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

        pub(super) fn ancestry() -> SelectStatement {
            let mut seed = Query::select().column("job").from("a").take();
            let recursive = Query::select()
                .expr(Expr::col(("c", "job_id")))
                .from_as("ancestry", "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "emergency_assignment_days"),
                    "e",
                    Expr::col(("e", "job_id")).equals(("x", "job")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id")).equals(("e", "source_claim_id")),
                )
                .take();
            seed.union(UnionType::Distinct, recursive).take()
        }
    }
    mod authorization {
        //! Authorized claim context inputs for allocation, import, and platform planning.
        use sea_query::{Expr, ExprTrait, Query, SelectStatement};

        pub(super) fn authorization() -> SelectStatement {
            let allocation = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "allocation_scope"), "s")
                .and_where(Expr::col(("s", "offer")).equals(("i", "job")))
                .and_where(Expr::col(("s", "teacher")).equals(("i", "person")))
                .take();
            let imported = Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "import_jobs"), "j")
                    .and_where(Expr::col(("j", "id")).equals(("i", "job")))
                    .take(),
            )
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "exchange_teachers"), "p")
                    .and_where(Expr::col(("p", "id")).equals(("i", "person")))
                    .take(),
            ));
            let planned = Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "plan_cat_actor"), "x")
                    .and_where(Expr::col(("x", "management")))
                    .and_where(Expr::col(("x", "jobs")))
                    .and_where(Expr::col(("x", "courses")))
                    .and_where(Expr::col(("x", "job")).equals(("i", "job")))
                    .take(),
            )
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "plan_cat_records"), "j")
                    .and_where(Expr::col(("j", "id")).equals(("i", "job")))
                    .take(),
            ))
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "plan_cat_quote"), "p")
                    .and_where(Expr::col(("p", "id")).equals(("i", "person")))
                    .take(),
            ));
            Query::select()
                .columns([
                    ("i", "job"),
                    ("i", "person"),
                    ("i", "request_id"),
                    ("i", "route"),
                ])
                .from_as("input", "i")
                .and_where(Expr::col(("i", "request_id")).is_not_null())
                .and_where(
                    Expr::exists(allocation)
                        .or(Expr::col(("i", "route"))
                            .is_in([
                                "/rpc/import_course_json",
                                "/rpc/import_course_json_batch_item",
                            ])
                            .and(imported))
                        .or(Expr::col(("i", "route"))
                            .eq("/rpc/platform_json_plan")
                            .and(planned)),
                )
                .take()
        }
    }
    mod claim_facts {
        use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

        pub(super) fn project(query: &mut SelectStatement) {
            let rejected = Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "company_lecturer_decisions"),
                    "d",
                    Expr::col(("d", "claim_id")).equals(("c", "id")),
                )
                .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
                .and_where(Expr::col(("d", "decision")).eq("rejected"))
                .and_where(Expr::col(("d", "rejection_released_at")).is_null())
                .take();
            let blocked = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "lecturer_id")).equals(("a", "person")))
                .and_where(Expr::col(("b", "blocked")))
                .and_where(
                    Expr::col(("b", "organisation_id"))
                        .equals(("r", "organisation_id"))
                        .or(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("private", "job_commission_offers"), "o")
                                .and_where(Expr::col(("o", "job_id")).equals(("a", "job")))
                                .and_where(
                                    Expr::col(("o", "organisation_id"))
                                        .equals(("b", "organisation_id")),
                                )
                                .take(),
                        ))
                        .or(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("private", "client_course_requests"), "q")
                                .join_as(
                                    JoinType::InnerJoin,
                                    "ancestry",
                                    "x",
                                    Expr::col(("x", "job")).equals(("q", "job_id")),
                                )
                                .and_where(
                                    Expr::col(("q", "organisation_id"))
                                        .equals(("b", "organisation_id")),
                                )
                                .take(),
                        )),
                )
                .take();
            let accepted = Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take();
            let staffing = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "course_json_staffing_context"), "c")
                .and_where(
                    Expr::col(("c", "transaction_id"))
                        .eq(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")),
                )
                .and_where(Expr::col(("c", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "person")))
                .take();
            let roster = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_lecturers"), "l")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "profiles"),
                    "p",
                    Expr::col(("p", "id"))
                        .equals(("l", "lecturer_id"))
                        .and(Expr::col(("p", "active"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "user_roles"),
                    "u",
                    Expr::col(("u", "user_id"))
                        .equals(("p", "id"))
                        .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
                )
                .and_where(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("l", "lecturer_id")).equals(("a", "person")))
                .take();
            let invited = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_publication_invitees"), "v")
                .and_where(Expr::col(("v", "job_id")).equals(("a", "job")))
                .and_where(Expr::col(("v", "lecturer_id")).equals(("a", "person")))
                .and_where(Expr::col(("v", "cancelled_at")).is_null())
                .take();

            query
                .expr_as(Expr::exists(rejected), "rejected")
                .expr_as(Expr::exists(blocked), "blocked")
                .expr_as(Expr::exists(accepted), "accepted")
                .expr_as(
                    Expr::col(("r", "id"))
                        .is_not_null()
                        .and(Expr::col(("j", "company_internal"))),
                    "internal_course",
                )
                .column(("r", "own_lecturers_only"))
                .expr_as(Expr::exists(staffing), "direct_staffing")
                .expr_as(Expr::exists(roster), "roster")
                .expr_as(Expr::col(("j", "status")).cast_as("text"), "status")
                .expr_as(Expr::col(("pub", "state")).cast_as("text"), "state")
                .expr_as(Expr::col(("pub", "audience")).cast_as("text"), "audience")
                .column(("pub", "selection_ends_at"))
                .expr_as(Expr::exists(invited), "invited");
        }
    }
    mod input {
        //! Request pins are accepted only on the dedicated command session.
        use crate::commands::{path, setting_uuid};
        use sea_query::{Expr, ExprTrait, Query, SelectStatement};

        pub(super) fn input(login: &str) -> SelectStatement {
            let actor = Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "market_actor"))
                    .take(),
            );
            Query::select()
                .expr_as(setting_uuid("luminovia.claim_job"), "job")
                .expr_as(setting_uuid("luminovia.claim_person"), "person")
                .expr_as(setting_uuid("luminovia.claim_request"), "request_id")
                .expr_as(path(), "route")
                .and_where(
                    Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")),
                )
                .and_where(actor)
                .take()
        }
    }
    mod training_facts {
        use crate::reader_scope::grant;
        use sea_query::{Expr, ExprTrait, Query, SelectStatement};

        pub(super) fn project(query: &mut SelectStatement) {
            let approval = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "training_block_assignment_approvals"), "h")
                .and_where(Expr::col(("h", "job_id")).equals(("a", "job")))
                .and_where(Expr::col(("h", "lecturer_id")).equals(("a", "person")))
                .and_where(Expr::col(("h", "approved_by")).equals(("actor", "id")))
                .and_where(Expr::col(("h", "request_id")).equals(("a", "request_id")))
                .take();
            let commission = Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_commission_offers"), "o")
                .and_where(Expr::col(("o", "job_id")).equals(("a", "job")))
                .take();
            let occupied = Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("a", "job")))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take();
            query
                .expr_as(Expr::col(("b", "job_id")).is_not_null(), "training")
                .columns([
                    ("b", "authorized_publication"),
                    ("b", "provisional"),
                    ("j", "claim_deadline"),
                ])
                .expr_as(Expr::col(("q", "state")).cast_as("text"), "qualification")
                .expr_as(
                    Expr::col(("actor", "id"))
                        .equals(("a", "person"))
                        .and(Expr::col(("actor", "teacher"))),
                    "self_teacher",
                )
                .expr_as(
                    Expr::col(("actor", "manager")).and(grant("courses.manage")),
                    "manager",
                )
                .expr_as(Expr::exists(approval), "approved")
                .columns([
                    ("a", "job"),
                    ("a", "person"),
                    ("b", "organisation_id"),
                    ("b", "module_key"),
                ])
                .expr_as(Expr::exists(commission), "commissioned")
                .expr_as(Expr::exists(occupied), "occupied");
        }
    }
    fn cte(name: &'static str, select: SelectStatement) -> CommonTableExpression {
        CommonTableExpression::new()
            .table_name(name)
            .query(select)
            .to_owned()
    }

    pub(super) fn context(login: &str) -> String {
        let mut ancestry = cte("ancestry", ancestry::ancestry());
        ancestry.columns(["job"]);
        let with = WithClause::new()
            .recursive(true)
            .cte(cte("input", input::input(login)))
            .cte(cte("a", authorization::authorization()))
            .cte(ancestry)
            .to_owned();
        let mut query = Query::select();
        claim_facts::project(&mut query);
        training_facts::project(&mut query);
        query
            .from("a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("a", "job")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_publication_plans"),
                "pub",
                Expr::col(("pub", "job_id")).equals(("a", "job")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_block_imports"),
                "b",
                Expr::col(("b", "job_id")).equals(("a", "job")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_module_qualifications"),
                "q",
                Expr::col(("q", "organisation_id"))
                    .equals(("b", "organisation_id"))
                    .and(Expr::col(("q", "module_key")).equals(("b", "module_key")))
                    .and(Expr::col(("q", "lecturer_id")).equals(("a", "person"))),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "actor",
                Expr::val(true),
            )
            .with_cte(with)
            .to_string(PostgresQueryBuilder)
    }

    #[test]
    fn context_keeps_authorization_gates_and_recursive_deduplication() {
        let sql = context("claim_fixture_login");
        assert!(sql.starts_with("WITH RECURSIVE"));
        assert!(sql.contains("SESSION_USER") && sql.contains("'claim_fixture_login'"));
        assert!(sql.contains(r#""request_id" IS NOT NULL"#));
        assert!(sql.contains(r#""allocation_scope""#));
        assert!(sql.contains("/rpc/platform_json_plan"));
        assert!(sql.contains(" UNION ") && !sql.contains(" UNION ALL "));
        assert!(sql.contains(r#"CROSS JOIN "private"."market_actor" AS "actor""#));
        assert!(!sql.ends_with(';'));
    }

    #[test]
    fn context_preserves_projected_fact_order() {
        let sql = context("claim_fixture_login");
        let mut tail = sql.as_str();
        for field in [
            "rejected",
            "blocked",
            "accepted",
            "internal_course",
            "direct_staffing",
            "roster",
            "status",
            "state",
            "audience",
            "invited",
            "training",
            "qualification",
            "self_teacher",
            "manager",
            "approved",
            "commissioned",
            "occupied",
        ] {
            tail = tail
                .split_once(&format!(" AS \"{field}\""))
                .unwrap_or_else(|| panic!("missing projected field {field}"))
                .1;
        }
    }
}
#[path = "claim_rules_dao.rs"]
mod dao;
use std::io::{self, Write};
mod hooks {
    //! Leave immutable rows and permanent-deletion fences untouched.
    //! Only a previously checked internal writer statement is eligible. A timed
    //! rule expiring between the fact read and the insert is rechecked in PostgreSQL.
    use luminovia_backend::invoice_repository::activity_fingerprint;
    use luminovia_backend::invoice_repository::business_activity as sql;
    use std::io::{self, Write};
    const SIGNATURES: &[(&str, &str)] = &[
        (
            "check_claim_capacity()",
            "227a08dca90f6a4b9b246556fb94ed7ab83e94e3bb43adb96399c3daa06a61d5",
        ),
        (
            "active_company_lecturers(uuid)",
            "98aa25a95ca4a261fa18bbfdaf55e0ae7c37388dc7b41ae9283b30a8263a15b8",
        ),
        (
            "apply_role_claim_rate()",
            "2b6dd6eb6c72a27382e73308c4ad6f447cd62ea3873ee3aba39c0ea71930fea2",
        ),
        (
            "calculate_training_components(uuid, jsonb, numeric, numeric, jsonb)",
            "248fcbf652117b937fcb1182ebc1394808e2e87b9773783d89569811f50dbc62",
        ),
        (
            "capture_claim_revenue()",
            "209d5f82706418beb74796170bbb0e7433e9e5385df66211e2b028fc9be754af",
        ),
        (
            "company_lecturer_blocked(uuid, uuid)",
            "4961111e34b0467d3b90f6b6a27ec911018ea18715c34c805c9749089bc30b18",
        ),
        (
            "company_rejected_lecturer(uuid, uuid)",
            "dd46b2e0a0842c95b64884077416ca78ce0415b26ae3c399b720932ec96379a8",
        ),
        (
            "course_json_direct_staffing(uuid, uuid)",
            "efbe2e15df8e0456bd14f0ea3563577de31b8ba7527a3c48ca1a2887e078b0df",
        ),
        (
            "course_lecturer_blocked(uuid, uuid)",
            "3b1f3bfff7af32a95e833724450413b84d09dcc0abaf1a22648881fe122fae45",
        ),
        (
            "enforce_company_rejection_on_claim()",
            "3dcf2591807367aed91fdf74bae9441340e80df7b196f5c7b751ec4c8cbb53b7",
        ),
        (
            "guard_company_lecturer_block_on_claim()",
            "13926c78cb28d7333494bd30af9369d6370d6fdeeac0bbed4783f66fb635f7fd",
        ),
        (
            "guard_training_block_claim()",
            "2baf975fd7c834b66b3dded5f9cb3f66155f362988133d526431589d1a82fb62",
        ),
        (
            "job_lecturer_blocked(uuid, uuid)",
            "9da48b5cff8d052f50a840667a0805b09c1c5359c7d40af7987211ed871f2a15",
        ),
        (
            "job_lecturer_blocked_before_company_audience(uuid, uuid)",
            "1f1e5390aea1b64b49804b56d5c2a9649ffe684e267a0cd5d729b58858b27036",
        ),
        (
            "job_publication_audience_blocks(uuid, uuid)",
            "b88670fde354fb28ba3a7271273d1b12da116467b975d973b6816917c3fd3bfe",
        ),
        (
            "lecturer_actor()",
            "769b701110318e230782bc76c54ecbe27a84d56a765e7f67add962ddcf7d7a6e",
        ),
        (
            "lecturer_job_quote(uuid, uuid)",
            "0c2ec3a223cee24197b7fe4ca651c6befe26190e1db57c0f8de93df30d4938e0",
        ),
        (
            "lecturer_job_quote_before_training_components(uuid, uuid)",
            "4cf1d6907d5b7974045a01e1a82222edef54a5da4416fb58456b373c9420197e",
        ),
        (
            "lecturer_user(uuid)",
            "039509ca44a2bdefc410644708b8d1f9e03318c5a0982e5ec4518a5506048420",
        ),
        (
            "training_block_eligibility(uuid, uuid)",
            "9dbf50f4cd3f652b6db51c0e9f46639af06bc0297bde053d1b1f451daf6ab6a7",
        ),
        (
            "training_block_manager()",
            "18287e6471d1156e18a5aeb3fd0d3d4f2b1edf63f81c8c0ea18c0a185e71d3ce",
        ),
        (
            "training_first_block_in_progress(uuid, uuid, boolean)",
            "c48b66c6e9531093ca323d24e35b5adadc18b4c6036894266f9f6665c1c446d5",
        ),
    ];

    const HOOKS: &[(&str, &str, &str, bool)] = &[
        (
            "claim_capacity_guard",
            "BEFORE INSERT OR UPDATE OF status",
            "check_claim_capacity",
            false,
        ),
        (
            "apply_role_claim_rate",
            "BEFORE INSERT",
            "apply_role_claim_rate",
            true,
        ),
        (
            "capture_claim_revenue",
            "AFTER INSERT",
            "capture_claim_revenue",
            true,
        ),
        (
            "company_rejection_claim_guard",
            "BEFORE INSERT",
            "enforce_company_rejection_on_claim",
            false,
        ),
        (
            "company_lecturer_block_on_claim",
            "BEFORE INSERT OR UPDATE OF job_id, lecturer_id, status",
            "guard_company_lecturer_block_on_claim",
            false,
        ),
        (
            "training_block_claim_guard",
            "BEFORE INSERT OR UPDATE OF status, job_id, lecturer_id",
            "guard_training_block_claim",
            false,
        ),
    ];

    use crate::trigger_verification::{self, Guard, Trigger};

    use crate::commands::{path, setting};
    use luminovia_backend::invoice_repository::{IntakeWrite, JobCommand, RecordedWrite};
    use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, QueryBuilder};

    fn signed(previous: &str, current: &str) -> Expr {
        crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into())
            .is_in([
                activity_fingerprint(previous),
                activity_fingerprint(current),
            ])
    }
    fn command() -> Expr {
        let allocation = setting("luminovia.claim_ledger")
            .eq("rust-v1")
            .and(path().is_in([
                "/rpc/claim_job",
                "/rpc/manual_assign_job",
                "/rpc/manual_assign_job_with_exception",
                "/rpc/confirm_training_block_assignment",
                "/rpc/claim_replacement",
                "/rpc/replace_job_lecturer",
                "/rpc/respond_job_substitution",
            ]))
            .and(signed(
                sql::CREATED_ALLOCATE_CLAIMS,
                JobCommand::Claim.signature(),
            ));
        let plan = path().eq("/rpc/platform_json_plan").and(signed(
            sql::CREATED_PLAN_CAT_CLAIMS,
            RecordedWrite::Claim.signature(),
        ));
        let import = path()
            .is_in([
                "/rpc/import_course_json",
                "/rpc/import_course_json_batch_item",
            ])
            .and(signed(
                sql::CREATED_IMPORT_CLAIMS,
                IntakeWrite::Claim.signature(),
            ));
        let internal = setting("luminovia.claim_ledger")
            .eq("internal")
            .and(Expr::col(("new", "amount")).eq(0))
            .and(Expr::col(("new", "total_amount")).eq(0))
            .and(Expr::col(("new", "currency")).eq("EUR"))
            .and(plan.or(import));
        allocation.or(internal)
    }
    fn matches(column: &'static str, key: &'static str) -> Expr {
        Expr::col(("new", column)).cast_as("text").eq(setting(key))
    }

    fn guard(login: &str, financial: bool) -> String {
        let caller = Expr::custom_keyword("SESSION_USER")
            .eq(Expr::val(login).cast_as("name"))
            .and(
                Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")),
            )
            .and(Expr::from(Func::cust("pg_catalog.pg_trigger_depth")).eq(0))
            .and(setting("luminovia.claim_checked").eq("rust-v2"));
        let mut checked = Expr::col(("new", "status"))
            .eq("confirmed")
            .and(matches("job_id", "luminovia.claim_job"))
            .and(matches("lecturer_id", "luminovia.claim_person"))
            .and(matches("idempotency_key", "luminovia.claim_request"));
        // The four admission guards check expiry again at INSERT. The two
        // accounting hooks must never post an already-booked Rust ledger twice.
        if !financial {
            let until = setting("luminovia.claim_until");
            let deadline =
                Expr::from(Func::cust("NULLIF").arg(until.clone()).arg("")).cast_as("timestamptz");
            checked = checked.and(
                until
                    .eq("")
                    .or(Expr::from(Func::cust("pg_catalog.statement_timestamp")).lt(deadline)),
            );
        }
        // A missing marker (NULL) must also run the installed trigger.
        let approved: Expr = Expr::case(caller, checked.and(command()))
            .finally(false)
            .into();
        let mut predicate = String::new();
        PostgresQueryBuilder.prepare_expr(&approved.is_not(true), &mut predicate);
        predicate
    }
    pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
        for &(signature, hash) in SIGNATURES {
            writeln!(
                out,
                "{};",
                trigger_verification::function(login, signature, hash)
            )?;
        }
        let admission = guard(login, false);
        let financial = guard(login, true);
        for &(name, event, func, legacy) in HOOKS {
            let trigger = Trigger {
                table: "public.job_claims",
                name,
                event,
                function: func,
                guard: Guard::Claim { financial: legacy },
            };
            let verify = trigger.verify(login, "");
            let predicate = if legacy { &financial } else { &admission };
            let seal = trigger.comment(login);
            writeln!(
                out,
                r#"{verify};
create or replace trigger {name} {event} on public.job_claims for each row
 when ({predicate})
 EXECUTE FUNCTION private.{func}();
{seal}
 \gexec"#
            )?;
        }
        Ok(())
    }

    #[test]
    fn claim_commands_keep_separate_authorities_and_expiry_checks() {
        for financial in [false, true] {
            let sql = guard("claim_fixture", financial);
            assert_eq!(sql.as_str().contains("luminovia.claim_until"), !financial);
            assert!(sql.as_str().contains("IS NOT TRUE"));
            assert!(sql.as_str().contains("pg_catalog.pg_trigger_depth() = 0"));
            for (old, current) in [
                (sql::CREATED_ALLOCATE_CLAIMS, JobCommand::Claim.signature()),
                (
                    sql::CREATED_PLAN_CAT_CLAIMS,
                    RecordedWrite::Claim.signature(),
                ),
                (sql::CREATED_IMPORT_CLAIMS, IntakeWrite::Claim.signature()),
            ] {
                for pin in [old, current] {
                    assert_eq!(sql.matches(&activity_fingerprint(pin)).count(), 1);
                }
            }
        }
    }

    pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
        HOOKS
            .iter()
            .map(|&(name, _, func, _)| {
                let hash = SIGNATURES
                    .iter()
                    .find(|(signature, _)| signature.strip_suffix("()") == Some(func))
                    .map(|&(_, hash)| hash)
                    .unwrap_or_default();
                (
                    "public.job_claims".into(),
                    name.into(),
                    func.into(),
                    hash.into(),
                )
            })
            .collect()
    }
}
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    use luminovia_backend::invoice_repository::{job_lock_statement, windows_statement};
    let context = context::context(login);
    dao::write_views(out, &context, &windows_statement(), &job_lock_statement())?;
    hooks::install(out, login)
}

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    hooks::trigger_pins()
}

#[test]
fn installer_gates_the_backend_and_previous_claim_statements() {
    let mut output = Vec::new();
    install(&mut output, "claim_fixture_login").unwrap();
    let output = String::from_utf8(output).unwrap();
    let windows = luminovia_backend::invoice_repository::windows_statement();
    let job_lock = luminovia_backend::invoice_repository::job_lock_statement();
    assert!(windows.ends_with(r#"FROM "private"."claim_rule_windows""#));
    assert!(job_lock.ends_with(r#"FROM "private"."claim_rule_locked_job" FOR UPDATE"#));

    let (context, rest) = output
        .split_once("create or replace view private.claim_rule_windows ")
        .unwrap();
    let (windows_view, rest) = rest
        .split_once("create or replace view private.claim_rule_locked_job ")
        .unwrap();
    let lock_view = rest.split_once("with local check option").unwrap().0;
    assert!(!context.contains(dao::LEGACY_WINDOWS_HASH));
    for (view, current, hash, other) in [
        (
            windows_view,
            windows,
            dao::LEGACY_WINDOWS_HASH,
            dao::LEGACY_JOB_LOCK_HASH,
        ),
        (
            lock_view,
            job_lock,
            dao::LEGACY_JOB_LOCK_HASH,
            dao::LEGACY_WINDOWS_HASH,
        ),
    ] {
        assert!(view.contains(&current));
        assert!(view.contains(hash));
        assert!(!view.contains(other));
        assert!(view.contains("pg_catalog.current_query()"));
        assert!(view.contains("pg_catalog.sha256("));
    }
    let normalized = windows_view
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(normalized.contains("AS MATERIALIZED"));
    assert!(windows_view.contains("LEFT JOIN LATERAL"));
    assert!(dao::pinned("", dao::LEGACY_WINDOWS_HASH).is_err());
    assert!(dao::pinned("invalid", "bad-hash").is_err());
}
