//! Single-job visibility, customer release and company membership are
//! independent. Assignment history is restricted again per lecturer.
use super::{Projection, commands::Commands};

mod calendar {
    use super::super::commands::uid;
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn dispatch_bookings() -> SelectStatement {
        let invoiced = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "invoice_items"), "i")
            .and_where(Expr::col(("i", "claim_id")).equals(("c", "id")))
            .take();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "job_id"),
                ("c", "status"),
                ("c", "lecturer_id"),
                ("c", "created_at"),
                ("p", "display_name"),
            ])
            .expr_as(Expr::exists(invoiced), "invoiced")
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("a", "manager")).or(Expr::col(("c", "lecturer_id")).eq(uid())))
            .take()
    }
    pub(super) fn dispatch_capacity() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("c", "job_id")])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take()
    }
    pub(super) fn dispatch_sessions() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "job_id"),
                ("s", "claim_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "released_at"),
            ])
            .from_as(("public", "assignment_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_bookings"),
                "c",
                Expr::col(("c", "id")).equals(("s", "claim_id")),
            )
            .take()
    }
    pub(super) fn dispatch_events() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "job_id"),
                ("e", "claim_id"),
                ("e", "event_type"),
                ("e", "created_at"),
                ("e", "id"),
            ])
            .expr_as(
                Expr::col(("a", "details")).binary(PgBinOper::CastJsonField, "reason"),
                "reason",
            )
            .from_as(("public", "claim_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_bookings"),
                "c",
                Expr::col(("c", "id")).equals(("e", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "audit_events"),
                "a",
                Expr::col(("a", "resource_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("a", "action")).eq("claim.cancelled"))
                    .and(Expr::col(("e", "event_type")).eq("cancelled")),
            )
            .take()
    }
    pub(super) fn dispatch_job_times() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "job_id"),
                ("s", "course_session_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("s", "job_id"))
                    .and(Expr::col(("a", "manager"))),
            )
            .take()
    }
    pub(super) fn dispatch_course_times() -> SelectStatement {
        let exists = |table: &'static str, alias: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", table), alias)
                    .and_where(Expr::col((alias, "session_id")).equals(("s", "id")))
                    .take(),
            )
        };
        Query::select()
            .expr_as(Expr::col(("a", "id")), "job_id")
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .expr_as(exists("course_attendance", "t"), "attendance")
            .expr_as(exists("course_attendance_audit", "t"), "reviewed")
            .expr_as(exists("course_attendance_evidence", "t"), "evidence")
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "course_run_id"))
                    .equals(("s", "course_run_id"))
                    .and(Expr::col(("a", "manager"))),
            )
            .take()
    }
}
mod contacts {
    //! Dispatch contacts and company scoped class projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn dispatch_attached() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "job_id"),
                ("d", "class_id"),
                ("d", "class_name"),
                ("d", "meeting_url"),
            ])
            .from_as(("private", "job_dispatch"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("d", "job_id"))
                    .and(Expr::col(("a", "organisation_id")).equals(("d", "organisation_id"))),
            )
            .and_where(may_see_class())
            .take()
    }
    pub(super) fn dispatch_companies() -> SelectStatement {
        Query::select()
            .column(("o", "id"))
            .from_as(("public", "organisations"), "o")
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(
                Expr::col(("a", "manager")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "dashboard_memberships"), "m")
                        .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                        .take(),
                )),
            )
            .take()
    }
    pub(super) fn dispatch_contacts() -> SelectStatement {
        let companies = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dispatch_companies"), "a")
                .and_where(Expr::col(("a", "id")).equals(("c", "organisation_id")))
                .take(),
        );
        let assigned = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dispatch_scope"), "a")
            .and_where(Expr::col(("a", "organisation_id")).equals(("c", "organisation_id")))
            .and_where(
                Expr::col(("a", "teacher")).and(
                    Expr::col(("a", "assigned"))
                        .and(Expr::col(("a", "released")).and(Expr::col(("a", "archived")).not())),
                ),
            )
            .take();
        Query::select()
            .columns([
                ("c", "organisation_id"),
                ("c", "id"),
                ("c", "name"),
                ("c", "email"),
                ("c", "phone"),
                ("c", "created_at"),
            ])
            .expr_as(
                Expr::col(("d", "organisation_id")).is_not_null(),
                "configured",
            )
            .expr_as(Expr::col(("d", "contact_id")), "default_id")
            .from_as(("public", "organisation_contacts"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("c", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_dispatch_settings"),
                "d",
                Expr::col(("d", "organisation_id")).equals(("c", "organisation_id")),
            )
            .and_where(Expr::col(("c", "archived_at")).is_null())
            .and_where(companies.or(Expr::exists(assigned)))
            .take()
    }
    pub(super) fn dispatch_course_contact() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("w", "contact_id")])
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_workspace_settings"),
                "w",
                Expr::col(("w", "run_id")).equals(("a", "course_run_id")),
            )
            .and_where(Expr::col(("a", "archived")).not())
            .and_where(may_see_class())
            .take()
    }
    pub(super) fn dispatch_classes() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "organisation_id"),
                ("c", "name"),
                ("c", "meeting_url"),
            ])
            .from_as(("private", "course_classes"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_companies"),
                "x",
                Expr::col(("x", "id")).equals(("c", "organisation_id")),
            )
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "reader_installation"))
                    .and_where(Expr::col("enabled"))
                    .take(),
            ))
            .take()
    }

    fn may_see_class() -> Expr {
        Expr::col(("a", "manager"))
            .or(Expr::col(("a", "company")))
            .or(Expr::col(("a", "teacher"))
                .and(Expr::col(("a", "assigned")))
                .and(Expr::col(("a", "released"))))
    }
}
mod dependencies {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn dispatch_dependencies() -> SelectStatement {
        let exists = |table: (&'static str, &'static str),
                      alias: &'static str,
                      correlation: Expr,
                      extra: Option<Expr>| {
            let mut query = Query::select();
            query
                .expr(Expr::val(1))
                .from_as(table, alias)
                .and_where(correlation);
            if let Some(predicate) = extra {
                query.and_where(predicate);
            }
            Expr::exists(query.take())
        };
        Query::select()
            .expr(Expr::col(("a", "id")))
            .column(("r", "published"))
            .expr_as(
                Expr::col(("t", "owner_organisation_id")).is_not_null(),
                "owned",
            )
            .expr_as(
                exists(
                    ("private", "client_course_requests"),
                    "q",
                    Expr::col(("q", "job_id")).equals(("a", "id")),
                    None,
                ),
                "requested",
            )
            .expr_as(
                exists(
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "course_run_id")).equals(("r", "id")),
                    Some(Expr::col(("j", "id")).ne(Expr::col(("a", "id")))),
                ),
                "sibling",
            )
            .expr_as(
                exists(
                    ("public", "course_enrolments"),
                    "e",
                    Expr::col(("e", "course_run_id")).equals(("r", "id")),
                    None,
                ),
                "enrolled",
            )
            .expr_as(
                exists(
                    ("public", "chat_rooms"),
                    "x",
                    Expr::col(("x", "course_run_id"))
                        .equals(("r", "id"))
                        .or(Expr::col(("x", "job_id")).equals(("a", "id"))),
                    None,
                ),
                "rooms",
            )
            .expr_as(
                exists(
                    ("private", "course_class_assignments"),
                    "x",
                    Expr::col(("x", "course_id")).equals(("r", "id")),
                    None,
                ),
                "classes",
            )
            .expr_as(
                exists(
                    ("private", "course_workspace_settings"),
                    "x",
                    Expr::col(("x", "run_id")).equals(("r", "id")),
                    Some(Expr::col(("x", "contact_id")).is_not_null()),
                ),
                "contact",
            )
            .expr_as(
                exists(
                    ("private", "course_resources"),
                    "x",
                    Expr::col(("x", "run_id")).equals(("r", "id")),
                    Some(Expr::col(("x", "removed_at")).is_null()),
                ),
                "resources",
            )
            .expr_as(
                exists(
                    ("private", "course_readiness_settings"),
                    "x",
                    Expr::col(("x", "course_run_id")).equals(("r", "id")),
                    Some(Expr::col(("x", "meeting_url")).ne("")),
                ),
                "meeting",
            )
            .from_as(("private", "dispatch_scope"), "a")
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .and_where(Expr::col(("a", "manager")))
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn dependency_projection_keeps_manager_gate_and_aliases() {
            let sql = dispatch_dependencies().to_string(PostgresQueryBuilder);
            for fragment in [
                r#"WHERE "a"."manager""#,
                r#""q"."job_id" = "a"."id""#,
                r#""x"."course_run_id" = "r"."id" OR "x"."job_id" = "a"."id""#,
                r#""x"."removed_at" IS NULL"#,
            ] {
                assert!(sql.contains(fragment), "missing {fragment}: {sql}");
            }
        }
    }
}
mod scope {
    //! Job visibility, pricing disclosure, and briefing release facts.
    use crate::reader_scope::grant;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn dispatch_scope() -> SelectStatement {
        let company_jobs = Query::select()
            .column(("x", "job_id"))
            .from_as(("private", "reader_job_owners"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "d",
                Expr::col(("d", "organisation_id")).equals(("x", "organisation_id")),
            )
            .take();
        let released = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_customer_jobs"), "x")
                .and_where(Expr::col(("x", "id")).equals(("j", "id")))
                .take(),
        );
        let assigned = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "status"),
                ("j", "lifecycle_version"),
                ("j", "capacity"),
                ("j", "capacity_basis"),
                ("j", "course_run_id"),
                ("r", "organisation_id"),
            ])
            .expr_as(Expr::col(("r", "archived_at")).is_not_null(), "archived")
            .expr_as(Expr::col(("o", "id")).is_not_null(), "active")
            .columns([("a", "manager"), ("a", "teacher")])
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(Expr::col(("v", "id")).is_not_null(), "visible")
            .expr_as(Expr::col(("m", "job_id")).is_not_null(), "company")
            .expr_as(released, "released")
            .expr_as(assigned, "assigned")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::CrossJoin,
                ("private", "market_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "reader_visible_jobs"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            )
            .join_subquery(
                JoinType::LeftJoin,
                company_jobs,
                "m",
                Expr::col(("m", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("j", "course_run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .and_where(
                Expr::col(("v", "id"))
                    .is_not_null()
                    .or(Expr::col(("m", "job_id")).is_not_null()),
            )
            .take()
    }

    pub(super) fn dispatch_prices() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "total_amount"),
                ("o", "pricing_mode"),
                ("o", "gross_total_amount"),
            ])
            .expr_as(Expr::col(("o", "job_id")).is_not_null(), "commissioned")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("a", "visible"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .take()
    }

    pub(super) fn dispatch_references() -> SelectStatement {
        Query::select()
            .columns([
                ("b", "job_id"),
                ("b", "version"),
                ("b", "contact_visibility"),
            ])
            .from_as(("private", "job_briefings"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id")).equals(("b", "job_id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .take()
    }

    pub(super) fn dispatch_brief() -> SelectStatement {
        Query::select()
            .columns([
                ("b", "job_id"),
                ("b", "reference_url"),
                ("b", "reference_label"),
                ("b", "reference_description"),
                ("b", "contact_name"),
                ("b", "contact_email"),
                ("b", "contact_phone"),
                ("b", "contact_description"),
            ])
            .from_as(("private", "job_briefings"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dispatch_scope"),
                "a",
                Expr::col(("a", "id")).equals(("b", "job_id")),
            )
            .and_where(Expr::col(("a", "visible")))
            .and_where(Expr::col(("a", "released")))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, filtered_member, member, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn managed_job(field: &'static str) -> Expr {
        filtered_member(
            field,
            "dispatch_scope",
            "id",
            Expr::col("manager").or(Expr::col("company")),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let actor = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "market_actor"))
                .take(),
        );
        c.install_built(
            "dispatch_write_",
            actor,
            &[
                (
                    "jobs",
                    "id,lifecycle_version,status,capacity",
                    "public.jobs",
                    managed_job("id"),
                    "select,update(capacity,lifecycle_version)",
                ),
                (
                    "classes",
                    "id,organisation_id,name,meeting_url",
                    "private.course_classes",
                    member("organisation_id", "dispatch_companies", "id"),
                    "select,update(id)",
                ),
                (
                    "details",
                    "job_id,organisation_id,class_id,class_name,meeting_url,contact",
                    "private.job_dispatch",
                    managed_job("job_id"),
                    "select,insert,update(organisation_id,class_id,class_name,meeting_url,contact)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(
                            Expr::col("action").is_in(["job.dispatch_saved", "job.briefing.saved"]),
                        )
                        .and(managed_job("resource_id")),
                    "insert",
                ),
            ],
        )?;
        let manager = crate::commands::scalar_field("market_actor", "manager");
        c.install_built("dispatch_write_", manager, &[
        ("brief", "job_id,reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at", "private.job_briefings", Expr::val(true), "select,insert,update(reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at)"),
        ("requests", "actor_id,request_id,job_id,expected_version,request_payload,saved_version", "private.job_briefing_requests", Expr::col("actor_id").eq(uid()), "select,insert"),
    ])
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("dispatch_scope", scope::dispatch_scope()),
    built_view!("dispatch_prices", scope::dispatch_prices()),
    built_view!("dispatch_references", scope::dispatch_references()),
    built_view!("dispatch_brief", scope::dispatch_brief()),
    built_view!("dispatch_attached", contacts::dispatch_attached()),
    built_view!("dispatch_companies", contacts::dispatch_companies()),
    built_view!("dispatch_contacts", contacts::dispatch_contacts()),
    built_view!(
        "dispatch_course_contact",
        contacts::dispatch_course_contact()
    ),
    built_view!("dispatch_classes", contacts::dispatch_classes()),
    built_view!("dispatch_bookings", calendar::dispatch_bookings()),
    built_view!("dispatch_capacity", calendar::dispatch_capacity()),
    built_view!("dispatch_sessions", calendar::dispatch_sessions()),
    built_view!("dispatch_events", calendar::dispatch_events()),
    built_view!(
        "dispatch_dependencies",
        dependencies::dispatch_dependencies()
    ),
    built_view!("dispatch_job_times", calendar::dispatch_job_times()),
    built_view!("dispatch_course_times", calendar::dispatch_course_times()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn booking_scope_keeps_manager_or_own_claim_and_capacity_stays_confirmed() {
        let bookings = calendar::dispatch_bookings().to_string(PostgresQueryBuilder);
        assert!(bookings.contains(r#""a"."manager" OR "c"."lecturer_id" = (SELECT auth.uid())"#));
        assert!(bookings.contains(r#""i"."claim_id" = "c"."id""#));
        let capacity = calendar::dispatch_capacity().to_string(PostgresQueryBuilder);
        assert!(capacity.contains(r#""c"."status" = 'confirmed'"#));
    }

    #[test]
    fn dispatch_write_gates_jobs_and_company_scope_independently() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("dispatch_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let view = |name| {
            sql.split_once(&format!(
                "create or replace view private.dispatch_write_{name} "
            ))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
        };
        assert!(
            view("details")
                .contains(r#"FROM "private"."dispatch_scope" WHERE "manager" OR "company""#)
        );
        assert!(view("classes").contains(r#"SELECT "id" FROM "private"."dispatch_companies""#));
        assert!(view("brief").contains(r#"SELECT "manager" FROM "private"."market_actor""#));
    }
}
