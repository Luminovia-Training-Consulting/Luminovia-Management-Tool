use crate::{commands::setting_uuid, reader_scope::grant};
use sea_query::{
    Asterisk, CommonTableExpression, Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin},
    Query, SelectStatement, UnionType, WithClause,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn a(field: &'static str) -> Expr {
    c("a", field)
}
fn d(field: &'static str) -> Expr {
    c("d", field)
}
fn relation(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}
fn found(schema: &'static str, table: &'static str, alias: &'static str, filter: Expr) -> Expr {
    Expr::exists(relation(schema, table, alias).and_where(filter).take())
}
fn visible(value: Expr, table: &'static str, column: &'static str) -> Expr {
    value.in_subquery(
        Query::select()
            .column(column)
            .from(("private", table))
            .take(),
    )
}
fn role(roles: &[&'static str]) -> Expr {
    found(
        "private",
        "reader_roles",
        "rr",
        c("rr", "role").is_in(roles.iter().copied()),
    )
}
fn owner_roles(owner: Expr, roles: &[&'static str]) -> Expr {
    found(
        "public",
        "user_roles",
        "u",
        c("u", "user_id")
            .eq(owner)
            .and(c("u", "role").is_in(roles.iter().copied())),
    )
}
fn active_lecturer(owner: Expr) -> Expr {
    Expr::exists(
        relation("public", "profiles", "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                c("u", "user_id").equals(("p", "id")),
            )
            .and_where(c("p", "id").eq(owner))
            .and_where(c("p", "active"))
            .and_where(c("u", "role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    )
}
fn certificate_admin(owner: Expr) -> Expr {
    a("users").and(a("verify")).and(a("roles")).and(
        role(&["admin"])
            .or(role(&["management"]).and(owner_roles(owner, &["admin", "management"]).not())),
    )
}
fn route(name: &'static str) -> Expr {
    a("route").eq(name)
}
fn kind(name: &'static str) -> Expr {
    a("kind").eq(name)
}
fn scope(name: &'static str) -> Expr {
    a("scope").eq(name)
}

pub(super) fn reservation_room_access() -> SelectStatement {
    let second = Query::select()
        .column(("d", "room_id"))
        .from_as(("private", "reservation_document_targets"), "t")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            d("id").equals(("t", "id")),
        )
        .and_where(d("room_id").is_not_null())
        .take();
    let targets = Query::select()
        .expr_as(a("room_id"), "id")
        .from_as(("private", "reservation_request"), "a")
        .and_where(a("room_id").is_not_null())
        .union(UnionType::Distinct, second)
        .take();
    // Keep the request and its small set of candidate rooms outside both
    // visibility plans. A correlated OR of the two EXISTS checks lets the
    // planner expand alternative subplans through the full request graph.
    let candidates = Query::select()
        .columns([
            ("r", "id"),
            ("r", "kind"),
            ("a", "operational"),
            ("a", "participant"),
        ])
        .expr_as(a("id"), "actor_id")
        .from_as("targets", "t")
        .join_as(
            InnerJoin,
            ("public", "chat_rooms"),
            "r",
            c("r", "id").equals(("t", "id")),
        )
        .join_as(
            CrossJoin,
            ("private", "reservation_request"),
            "a",
            Expr::val(true),
        )
        .and_where(a("internal"))
        .take();
    let participant = Query::select()
        .column(("room", "id"))
        .from_as("candidates", "room")
        .join_as(
            InnerJoin,
            ("private", "reader_chat_peers"),
            "peer",
            c("peer", "room_id")
                .equals(("room", "id"))
                .and(c("peer", "user_id").equals(("room", "actor_id"))),
        )
        .and_where(c("room", "participant"))
        .and_where(c("room", "kind").eq("participant_course"))
        .take();
    Query::select()
        .column(("room", "id"))
        .from_as("candidates", "room")
        .join_as(
            InnerJoin,
            ("private", "reader_task_rooms"),
            "visible",
            c("visible", "id").equals(("room", "id")),
        )
        .and_where(c("room", "operational"))
        .union(UnionType::Distinct, participant)
        .with_cte(
            WithClause::new()
                .cte(
                    CommonTableExpression::new()
                        .table_name("targets")
                        .query(targets)
                        .to_owned(),
                )
                .cte(
                    CommonTableExpression::new()
                        .table_name("candidates")
                        .materialized(true)
                        .query(candidates)
                        .to_owned(),
                )
                .to_owned(),
        )
        .take()
}

// Both scope and document checks consult room access twice. Share only the
// bounded set of authorized request, replacement and replay rooms inside
// each statement. Never reuse a permission result across statements.
fn permitted_rooms() -> WithClause {
    WithClause::new()
        .cte(
            CommonTableExpression::new()
                .table_name("permitted_rooms")
                .materialized(true)
                .query(
                    Query::select()
                        .column("id")
                        .from(("private", "reservation_room_access"))
                        .take(),
                )
                .to_owned(),
        )
        .to_owned()
}

fn permitted_room(id: Expr) -> Expr {
    id.in_subquery(Query::select().column("id").from("permitted_rooms").take())
}

pub(super) fn reservation_document_access() -> SelectStatement {
    let row = |table, alias| {
        found(
            "private",
            table,
            alias,
            c(alias, "document_id").equals(("d", "id")),
        )
    };
    let credit = a("internal")
        .and(c("permitted", "gross"))
        .and(d("status").eq("clean"))
        .and(d("kind").eq("invoice"));
    let archived_intake = Expr::exists(
        relation("private", "company_invoice_intakes", "x")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "id")
                    .equals(("x", "document_version_id"))
                    .and(c("v", "document_id").equals(("d", "id"))),
            )
            .and_where(c("x", "document_id").equals(("d", "id")))
            .and_where(c("x", "status").is_in(["pending", "approved"]))
            .and_where(c("v", "status").eq("clean"))
            .and_where(d("current_version_id").equals(("v", "id")))
            .and_where(
                c("permitted", "gross")
                    .or(a("jobs").and(a("organisations")).and(role(&["management"])))
                    .or(visible(
                        c("x", "organisation_id"),
                        "dashboard_memberships",
                        "organisation_id",
                    )),
            )
            .take(),
    );
    let invoice = d("status")
        .eq("clean")
        .and(d("kind").eq("invoice"))
        .and(found(
            "private",
            "accounting_customer_invoices",
            "i",
            c("i", "document_id")
                .equals(("d", "id"))
                .and(c("permitted", "gross").or(visible(
                    c("i", "organisation_id"),
                    "dashboard_memberships",
                    "organisation_id",
                ))),
        ));
    let job_scope = || d("scope").is_in(["job_before", "job_after"]);
    let hidden_material = d("kind").eq("material").and(job_scope()).and(
        found(
            "private",
            "reader_visible_jobs",
            "j",
            c("j", "id").equals(("d", "job_id")),
        )
        .not(),
    );
    let certificate = d("scope")
        .eq("personal")
        .and(d("kind").eq("certificate"))
        .and(d("uploaded_by").equals(("a", "id")))
        .and(d("owner_id").ne(a("id")))
        .and(certificate_admin(d("owner_id")))
        .and(active_lecturer(d("owner_id")));
    let room = || permitted_room(d("room_id"));
    let own = || d("owner_id").equals(("a", "id"));
    let message = d("message_only").not().or(d("scope")
        .eq("room")
        .and(d("kind").eq("chat"))
        .and(room())
        .and(
            own().or(found(
                "public",
                "messages",
                "m",
                c("m", "document_id")
                    .equals(("d", "id"))
                    .and(c("m", "room_id").equals(("d", "room_id")))
                    .and(c("m", "deleted_at").is_null()),
            )),
        ));
    let support = Expr::exists(
        relation("private", "support_attachments", "x")
            .join_as(
                InnerJoin,
                ("private", "support_tickets"),
                "t",
                c("t", "id").equals(("x", "ticket_id")),
            )
            .and_where(c("x", "document_id").equals(("d", "id")))
            .and_where(
                c("permitted", "support").or(c("x", "internal")
                    .not()
                    .and(c("t", "requester_id").equals(("a", "id")))),
            )
            .take(),
    );
    let booked_lecturer_cv = d("kind")
        .eq("cv")
        .and(d("status").eq("clean"))
        .and(d("current_version_id").is_not_null())
        .and(a("client"))
        .and(Expr::exists(
            relation("public", "document_versions", "v")
                .and_where(c("v", "id").equals(("d", "current_version_id")))
                .and_where(c("v", "document_id").equals(("d", "id")))
                .and_where(c("v", "status").eq("clean"))
                .take(),
        ))
        .and(Expr::exists(
            relation("public", "job_claims", "c")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    c("j", "id")
                        .equals(("c", "job_id"))
                        .and(c("j", "status").ne("archived")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "reader_job_owners"),
                    "o",
                    c("o", "job_id").equals(("j", "id")),
                )
                .join_as(
                    InnerJoin,
                    ("private", "dashboard_memberships"),
                    "m",
                    c("m", "organisation_id").equals(("o", "organisation_id")),
                )
                .and_where(c("c", "lecturer_id").equals(("d", "owner_id")))
                .and_where(c("c", "status").eq("confirmed"))
                .and_where(
                    Expr::exists(
                        relation("public", "course_runs", "r")
                            .and_where(c("r", "id").equals(("j", "course_run_id")))
                            .and_where(c("r", "archived_at").is_not_null())
                            .take(),
                    )
                    .not(),
                )
                .and_where(
                    Expr::exists(
                        relation("private", "company_lecturer_blocks", "b")
                            .and_where(c("b", "organisation_id").equals(("m", "organisation_id")))
                            .and_where(c("b", "lecturer_id").equals(("c", "lecturer_id")))
                            .and_where(c("b", "blocked"))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        ));
    let personal = own()
        .or(d("kind").eq("cv").and(a("users")))
        .or(booked_lecturer_cv)
        .or(d("kind")
            .eq("contract")
            .and(c("permitted", "contract_read")))
        .or(d("kind").eq("invoice").and(a("finance")));
    let job = a("jobs")
        .or(found(
            "public",
            "job_claims",
            "c",
            c("c", "job_id")
                .equals(("d", "job_id"))
                .and(c("c", "lecturer_id").equals(("a", "id")))
                .and(c("c", "status").eq("confirmed")),
        ))
        .or(d("scope").eq("job_before").and(a("teacher")).and(found(
            "public",
            "jobs",
            "j",
            c("j", "id")
                .equals(("d", "job_id"))
                .and(c("j", "status").eq("published")),
        )));
    let per_scope: Expr = Expr::case(row("support_attachments", "x"), support)
        .case(d("scope").eq("room"), room())
        .case(d("scope").eq("personal"), personal)
        .finally(job)
        .into();
    let general = job_scope()
        .not()
        .or(a("jobs"))
        .or(a("teacher"))
        .and(
            d("scope")
                .ne("personal")
                .or(d("kind").ne("contract"))
                .or(own())
                .or(d("uploaded_by").equals(("a", "id")).and(a("contracts"))),
        )
        .and(message)
        .and(per_scope);
    let allowed: Expr = Expr::case(row("accounting_customer_credit_notes", "n"), credit)
        .case(
            row("company_invoice_intakes", "x"),
            a("internal")
                .and(d("status").eq("clean"))
                .and(archived_intake),
        )
        .case(row("accounting_customer_invoices", "i"), invoice)
        .case(hidden_material, false)
        .case(certificate, true)
        .finally(general)
        .into();
    let permitted = Query::select()
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(grant("contracts.read"), "contract_read")
        .expr_as(grant("support.manage"), "support")
        .take();
    Query::select()
        .column(("d", "id"))
        .from_as(("private", "reservation_document_targets"), "target")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            d("id").equals(("target", "id")),
        )
        .join_as(
            CrossJoin,
            ("private", "reservation_request"),
            "a",
            Expr::val(true),
        )
        .join_lateral(InnerJoin, permitted, "permitted", Expr::val(true))
        .and_where(a("operational"))
        .and_where(d("deleted_at").is_null())
        .and_where(d("kind").is_not_in([
            "participant_submission",
            "organisation_contract",
            "portfolio_evidence",
            "scorm_package",
            "h5p_package",
            "expense_receipt",
        ]))
        .and_where(
            found(
                "private",
                "learning_file_fences",
                "f",
                c("f", "id").equals(("d", "id")),
            )
            .not(),
        )
        .and_where(allowed)
        .with_cte(permitted_rooms())
        .take()
}

pub(super) fn reservation_contract_target() -> SelectStatement {
    let organisation = found(
        "private",
        "dashboard_memberships",
        "m",
        c("m", "organisation_id").equals(("o", "id")),
    );
    let eligible: Expr = Expr::case(a("client"), organisation)
        .finally(a("organisations").and(a("contracts")))
        .into();
    Query::select()
        .column(("o", "id"))
        .expr_as(a("client"), "company_shared")
        .from_as(("private", "reservation_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            c("o", "id").eq(setting_uuid("luminovia.resv_organisation")),
        )
        .and_where(route("/rpc/reserve_organisation_contract"))
        .and_where(c("o", "archived_at").is_null())
        .and_where(eligible)
        .take()
}

pub(super) fn reservation_scope() -> SelectStatement {
    let self_owned = || a("owner_id").equals(("a", "id"));
    let room = || permitted_room(a("room_id"));
    let invoice = scope("personal")
        .and(self_owned().or(a("finance")))
        .and(active_lecturer(a("owner_id")));
    let delegated = scope("personal")
        .and(found(
            "public",
            "profiles",
            "p",
            c("p", "id").equals(("a", "owner_id")).and(c("p", "active")),
        ))
        .and(
            kind("contract")
                .and(a("contracts"))
                .or(kind("invoice").and(a("finance")))
                .or(kind("cv").and(a("users")))
                .or(kind("certificate")
                    .and(certificate_admin(a("owner_id")))
                    .and(owner_roles(a("owner_id"), &["lecturer", "senior_lecturer"]))),
        );
    let base_scope = scope("personal")
        .and(a("room_id").is_null())
        .and(a("job_id").is_null())
        .or(scope("room")
            .and(kind("chat"))
            .and(a("job_id").is_null())
            .and(room()))
        .or(a("scope")
            .is_in(["job_before", "job_after"])
            .and(kind("material"))
            .and(a("room_id").is_null())
            .and(a("jobs"))
            .and(found(
                "public",
                "jobs",
                "j",
                c("j", "id").equals(("a", "job_id")),
            )));
    let generic = route("/rpc/reserve_document")
        .and(a("message_only").not())
        .and(a("kind").is_in([
            "material",
            "chat",
            "cv",
            "certificate",
            "contract",
            "invoice",
            "avatar",
        ]))
        .and(a("kind").ne("invoice").or(invoice))
        .and(self_owned().or(delegated))
        .and(base_scope);

    // Both branches operate on the same actor and route. Resolve the academy
    // policy once rather than planning a second correlated lookup for chat.
    let mut permissions = permitted_rooms();
    permissions.cte(
        CommonTableExpression::new()
            .table_name("academy_access")
            .materialized(true)
            .query(
                Query::select()
                    .columns(["route", "room_id"])
                    .from(("private", "academy_upload_scope"))
                    .and_where(Expr::col("internal").not())
                    .take(),
            )
            .to_owned(),
    );
    let academy = |room: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as("academy_access", "x")
                .and_where(c("x", "route").equals(("a", "route")))
                .and_where(room)
                .take(),
        )
    };
    let mut personal = route("/rpc/reserve_organisation_contract")
        .and(kind("contract"))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reservation_contract_target"))
                .take(),
        ));
    for (name, k) in [
        ("/rpc/reserve_expense_receipt", "expense_receipt"),
        (
            "/rpc/reserve_learning_portfolio_evidence",
            "portfolio_evidence",
        ),
        ("/rpc/reserve_course_h5p_package", "h5p_package"),
        ("/rpc/reserve_course_scorm_package", "scorm_package"),
    ] {
        personal = personal.or(route(name).and(kind(k)));
    }
    personal = personal
        .or(a("route")
            .is_in([
                "/rpc/reserve_course_submission",
                "/rpc/reserve_course_assignment_submission",
                "/rpc/reserve_course_exam_submission",
            ])
            .and(kind("participant_submission")))
        .or(a("route")
            .is_in([
                "/rpc/reserve_academy_course_material",
                "/rpc/reserve_academy_student_exam_pdf",
                "/rpc/reserve_academy_answer_key_pdf",
                "/rpc/reserve_academy_attendance_pdf",
            ])
            .and(kind("material"))
            .and(academy(c("x", "room_id").is_null())));
    let locked = a("room_id")
        .eq(setting_uuid("luminovia.resv_locked_room"))
        .or(route("/rpc/reserve_message_document").and(found(
            "public",
            "chat_rooms",
            "r",
            c("r", "id")
                .equals(("a", "room_id"))
                .and(c("r", "kind").ne("participant_course")),
        )));
    let chat = a("route")
        .is_in([
            "/rpc/reserve_course_chat_document",
            "/rpc/reserve_message_document",
        ])
        .and(room())
        .and(locked)
        .or(route("/rpc/reserve_academy_course_chat_file")
            .and(academy(c("x", "room_id").equals(("a", "room_id")))));
    let specialised = a("route")
        .ne("/rpc/reserve_document")
        .and(self_owned())
        .and(a("replace_id").is_null())
        .and(a("job_id").is_null())
        .and(
            scope("personal")
                .and(a("room_id").is_null())
                .and(a("message_only").not())
                .and(personal)
                .or(scope("room")
                    .and(kind("chat"))
                    .and(a("message_only"))
                    .and(chat)),
        );
    Query::select()
        .column(("a", Asterisk))
        .from_as(("private", "reservation_request"), "a")
        .and_where(a("client_id").is_not_null())
        .and_where(a("owner_id").is_not_null())
        .and_where(generic.or(specialised))
        .with_cte(permissions)
        .take()
}

#[test]
fn academy_access_keeps_internal_route_and_room_checks_in_one_plan() {
    let sql = reservation_scope().to_string(sea_query::PostgresQueryBuilder);
    assert_eq!(
        sql.matches(r#""private"."academy_upload_scope""#).count(),
        1
    );
    assert_eq!(sql.matches(r#"FROM "academy_access" AS "x""#).count(), 2);
    assert_eq!(sql.matches(r#""x"."route" = "a"."route""#).count(), 2);
    assert!(sql.contains(r#""x"."room_id" IS NULL"#));
    assert!(sql.contains(r#""x"."room_id" = "a"."room_id""#));
}

pub(super) fn reservation_room_target() -> SelectStatement {
    Query::select()
        .expr_as(
            c("r", "kind").eq("participant_course"),
            "participant_course",
        )
        .from_as(("private", "reservation_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "chat_rooms"),
            "r",
            c("r", "id").equals(("a", "room_id")),
        )
        .and_where(a("route").is_in([
            "/rpc/reserve_message_document",
            "/rpc/reserve_course_chat_document",
        ]))
        .and_where(visible(c("r", "id"), "reservation_room_access", "id"))
        .take()
}

pub(super) fn reservation_course_message_replacement() -> SelectStatement {
    Query::select()
        .column(("d", "id"))
        .from_as(("private", "reservation_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            d("id").equals(("a", "replace_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "chat_rooms"),
            "r",
            c("r", "id")
                .equals(("d", "room_id"))
                .and(c("r", "kind").eq("participant_course")),
        )
        .and_where(route("/rpc/reserve_document"))
        .and_where(d("message_only"))
        .and_where(
            d("owner_id")
                .equals(("a", "id"))
                .or(d("uploaded_by").equals(("a", "id"))),
        )
        .take()
}

#[test]
fn each_reservation_gate_plans_the_scoped_room_set_only_once() {
    for query in [reservation_scope(), reservation_document_access()] {
        let sql = query.to_string(sea_query::PostgresQueryBuilder);
        assert_eq!(
            sql.matches(r#""private"."reservation_room_access""#)
                .count(),
            1
        );
        assert_eq!(sql.matches(r#"FROM "permitted_rooms""#).count(), 2);
        assert!(sql.contains("MATERIALIZED"));
    }
}

#[test]
fn room_access_splits_visibility_plans_after_internal_target_selection() {
    let sql = reservation_room_access()
        .to_string(sea_query::PostgresQueryBuilder)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let (targets, rest) = sql.split_once(r#""candidates" AS MATERIALIZED"#).unwrap();
    assert!(targets.contains(r#""private"."reservation_document_targets""#));
    assert!(targets.contains(r#""a"."room_id" IS NOT NULL"#));
    assert!(targets.contains(r#""d"."room_id" IS NOT NULL"#));
    let (selection, branches) = rest.split_once(r#"WHERE "a"."internal""#).unwrap();
    assert!(selection.contains(r#""r"."id" = "t"."id""#));
    assert!(selection.contains(r#""a"."id" AS "actor_id""#));
    let (staff, participant) = branches.split_once(" UNION ").unwrap();
    assert!(staff.contains(r#""private"."reader_task_rooms""#));
    assert!(staff.contains(r#""visible"."id" = "room"."id""#));
    assert!(staff.contains(r#"WHERE "room"."operational""#));
    assert!(participant.contains(r#""private"."reader_chat_peers""#));
    assert!(participant.contains(r#""peer"."room_id" = "room"."id""#));
    assert!(participant.contains(r#""peer"."user_id" = "room"."actor_id""#));
    assert!(
        participant
            .contains(r#"WHERE "room"."participant" AND "room"."kind" = 'participant_course'"#)
    );
    assert!(!branches.contains(" UNION ALL ") && !branches.contains(" OR "));
}

#[test]
fn reservations_keep_document_class_priority_and_exact_room_scope() {
    let access = reservation_document_access().to_string(sea_query::PostgresQueryBuilder);
    let credit = access.find("accounting_customer_credit_notes").unwrap();
    let intake = access.find("company_invoice_intakes").unwrap();
    let invoice = access.find("accounting_customer_invoices").unwrap();
    assert!(credit < intake && intake < invoice);
    assert!(access.contains("JOIN LATERAL") && access.contains("learning_file_fences"));

    let scope = reservation_scope().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "luminovia.resv_locked_room",
        "academy_upload_scope",
        "/rpc/reserve_course_chat_document",
        "/rpc/reserve_academy_course_chat_file",
        "reservation_room_access",
    ] {
        assert!(scope.contains(marker), "{scope}");
    }
    for guard in [
        "reader_job_owners",
        "dashboard_memberships",
        "company_lecturer_blocks",
        "course_runs",
        "archived_at",
        "current_version_id",
    ] {
        assert!(access.contains(guard), "missing {guard} in {access}");
    }
}
