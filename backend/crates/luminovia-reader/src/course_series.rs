use super::{Projection, commands::Commands};
use crate::commands::setting;
use sea_query::{Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

mod calendar {
    //! Typed course series calendar and receipt facts.
    use crate::{commands::path, reader_scope::grant};
    use sea_query::extension::postgres::{PgBinOper, PgFunc};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    pub(super) fn calendar_actor() -> SelectStatement {
        let active = Expr::col(("a", "internal")).or(Func::coalesce([
            Expr::col(("i", "expires_at")).gt(Func::cust("pg_catalog.statement_timestamp")),
            Expr::val(false),
        ]));
        Query::select()
            .columns([("a", "id"), ("a", "manager"), ("a", "internal")])
            .expr_as(active, "active")
            .expr_as(
                grant("jobs.manage").and(grant("finance.gross.read")),
                "offers",
            )
            .from_as(("private", "creator_actor"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(path().is_in([
                "/rpc/course_series_for_run",
                "/rpc/plan_course_series",
                "/rpc/revise_course_series",
                "/rpc/copy_training_course",
            ]))
            .and_where(
                Expr::col(("a", "internal")).or(Expr::col(("a", "manager"))
                    .and(
                        Expr::col(("i", "starts_at"))
                            .lte(Func::cust("pg_catalog.statement_timestamp")),
                    )
                    .and(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                    .and(
                        Expr::col(("i", "expires_at"))
                            .gt(Func::cust("pg_catalog.statement_timestamp"))
                            .or(Expr::col(("i", "grace_until"))
                                .gt(Func::cust("pg_catalog.statement_timestamp"))),
                    )),
            )
            .take()
    }

    pub(super) fn calendar_runs() -> SelectStatement {
        let organisation = Expr::exists(
            one("public", "organisations", "o")
                .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("o", "archived_at")).is_null())
                .take(),
        );
        let membership = Expr::exists(
            one("private", "dashboard_memberships", "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id"), ("r", "time_zone")])
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "calendar_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "manager"))
                    .and(Expr::col(("r", "organisation_id")).is_null())
                    .or(organisation.and(Expr::col(("a", "manager")).or(membership))),
            )
            .take()
    }

    pub(super) fn calendar_receipt() -> SelectStatement {
        let single_run = super::uuid_array(Expr::col(("r", "id")));
        Query::select()
            .columns([
                ("q", "actor_id"),
                ("q", "request_id"),
                ("q", "organisation_id"),
                ("q", "time_zone"),
                ("q", "patterns"),
                ("q", "run_ids"),
            ])
            .from_as(("private", "course_series_requests"), "q")
            .join_as(
                JoinType::InnerJoin,
                ("private", "calendar_runs"),
                "r",
                Expr::col(("q", "run_ids")).binary(PgBinOper::Contains, single_run),
            )
            .and_where(super::text_pin(
                Expr::col(("r", "id")),
                "luminovia.series_anchor",
            ))
            .take()
    }

    pub(super) fn calendar_details() -> SelectStatement {
        let allocated = Expr::exists(
            one("public", "jobs", "j")
                .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
                .take(),
        );
        let enrolled = Expr::exists(
            one("public", "course_enrolments", "e")
                .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
                .take(),
        );
        let owned = Expr::exists(
            one("public", "course_templates", "t")
                .and_where(Expr::col(("t", "id")).equals(("r", "template_id")))
                .and_where(
                    Expr::col(("t", "owner_organisation_id")).equals(("r", "organisation_id")),
                )
                .and_where(Expr::col(("t", "archived_at")).is_null())
                .take(),
        );
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "time_zone"),
                ("r", "published"),
            ])
            .expr_as(Expr::col(("r", "archived_at")).is_not_null(), "archived")
            .expr_as(allocated, "allocated")
            .expr_as(enrolled, "enrolled")
            .expr_as(owned, "owned")
            .columns([
                ("c", "class_id"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("d", "defaults"),
            ])
            .from_as(("private", "calendar_receipt"), "q")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).eq(PgFunc::any(Expr::col(("q", "run_ids")))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "calendar_runs"),
                "a",
                Expr::col(("a", "id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_class_assignments"),
                "c",
                Expr::col(("c", "course_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("r", "id")),
            )
            .and_where(
                Expr::col(("q", "actor_id"))
                    .eq(crate::commands::uid())
                    .or(crate::commands::scalar_field("calendar_actor", "manager")),
            )
            .take()
    }

    pub(super) fn calendar_history() -> SelectStatement {
        let linked = [
            ("public", "job_sessions", "course_session_id"),
            ("private", "course_attendance", "session_id"),
            ("private", "course_attendance_audit", "session_id"),
            ("private", "course_attendance_evidence", "session_id"),
            ("private", "training_session_delivery", "course_session_id"),
        ]
        .into_iter()
        .map(|(schema, table, column)| {
            Expr::exists(
                one(schema, table, "x")
                    .and_where(Expr::col(("x", column)).equals(("s", "id")))
                    .take(),
            )
        })
        .reduce(Expr::or)
        .unwrap_or_else(|| Expr::val(false));
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "course_run_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .expr_as(linked, "linked")
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "calendar_details"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .take()
    }

    pub(super) fn calendar_recorded() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("c", "class_id"),
                ("r", "delivery_type"),
                ("r", "venue"),
                ("d", "defaults"),
                ("x", "config"),
                ("s", "starts_at"),
                ("s", "ends_at"),
            ])
            .from_as(("private", "calendar_runs"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_class_assignments"),
                "c",
                Expr::col(("c", "course_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "training_session_delivery"),
                "x",
                Expr::col(("d", "overrides_enabled"))
                    .and(Expr::col(("x", "course_session_id")).equals(("s", "id"))),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(Expr::col(("s", "ends_at")).gt(Func::cust("pg_catalog.statement_timestamp")))
            .and_where(super::text_pin(
                Expr::col(("r", "organisation_id")),
                "luminovia.series_org",
            ))
            .take()
    }

    #[test]
    fn course_series_calendar_keeps_anchor_array_and_visibility_fences() {
        use sea_query::PostgresQueryBuilder;
        let actor = calendar_actor().to_string(PostgresQueryBuilder);
        let runs = calendar_runs().to_string(PostgresQueryBuilder);
        let receipt = calendar_receipt().to_string(PostgresQueryBuilder);
        let details = calendar_details().to_string(PostgresQueryBuilder);
        let history = calendar_history().to_string(PostgresQueryBuilder);
        let recorded = calendar_recorded().to_string(PostgresQueryBuilder);
        assert!(actor.contains("course_series_for_run") && actor.contains("grace_until"));
        assert!(runs.contains("dashboard_memberships") && runs.contains("archived_at"));
        assert!(receipt.contains("@>") && receipt.contains("series_anchor"));
        assert!(
            details.contains("ANY")
                && details.contains("allocated")
                && details.contains("defaults")
        );
        assert!(
            history.contains("course_attendance_audit") && history.contains("course_session_id")
        );
        assert!(recorded.contains("overrides_enabled") && recorded.contains("series_org"));
    }
}
mod copy {
    //! Copy-source facts retain the legacy row shape while withholding mutable data.
    use crate::commands::{path, scalar_field};
    use sea_query::{
        Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    fn null_jsonb() -> Expr {
        Expr::val(Option::<String>::None).cast_as("jsonb")
    }

    pub(super) fn copy_source() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("r", "template_id"),
                ("r", "time_zone"),
                ("r", "teaching_language"),
                ("r", "delivery_type"),
                ("d", "defaults"),
                ("d", "overrides_enabled"),
            ])
            .expr_as(Expr::col(("c", "id")), "contact")
            .from_as(("private", "calendar_actor"), "a")
            .join_as(CrossJoin, ("public", "course_runs"), "r", Expr::val(true))
            .join_as(
                InnerJoin,
                ("private", "calendar_runs"),
                "allowed",
                Expr::col(("allowed", "id")).equals(("r", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_course_delivery"),
                "d",
                Expr::col(("d", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                LeftJoin,
                ("private", "course_workspace_settings"),
                "w",
                Expr::col(("w", "run_id")).equals(("r", "id")),
            )
            .join_as(
                LeftJoin,
                ("public", "organisation_contacts"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("w", "contact_id"))
                    .and(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("c", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("a", "manager")))
            .and_where(Expr::col(("a", "internal")))
            .and_where(path().eq("/rpc/copy_training_course"))
            .and_where(super::text_pin(
                Expr::col(("r", "id")),
                "luminovia.copy_source",
            ))
            .take()
    }

    pub(super) fn copy_template() -> SelectStatement {
        Query::select()
            .column(("t", "id"))
            .expr_as(null_jsonb(), "data")
            .columns([
                ("t", "title"),
                ("t", "description"),
                ("t", "created_at"),
                ("t", "syllabus"),
                ("t", "prerequisites"),
                ("t", "archived_at"),
                ("t", "building_block_id"),
                ("t", "building_block_source_id"),
                ("t", "owner_organisation_id"),
                ("t", "exam_required"),
            ])
            .from_as(("public", "course_templates"), "t")
            .join_as(
                InnerJoin,
                ("private", "copy_source"),
                "r",
                Expr::col(("r", "template_id")).equals(("t", "id")),
            )
            .take()
    }

    pub(super) fn copy_tasks() -> SelectStatement {
        Query::select()
            .columns([("i", "id"), ("i", "label"), ("i", "client_visible")])
            .from_as(("private", "course_preparation_items"), "i")
            .join_as(
                InnerJoin,
                ("private", "copy_source"),
                "r",
                Expr::col(("r", "id")).equals(("i", "run_id")),
            )
            .take()
    }

    pub(super) fn copy_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
            .column(("d", "config"))
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("private", "copy_source"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_session_delivery"),
                "d",
                Expr::col(("d", "course_session_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("r", "overrides_enabled"))),
            )
            .take()
    }

    pub(super) fn copy_offers() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "created_at"),
                ("j", "title"),
                ("p", "currency"),
                ("p", "gross_amount"),
                ("p", "gross_total_amount"),
                ("j", "rate_unit"),
            ])
            .expr_as(
                Expr::col(("p", "platform_percent_override")),
                "platform_percent",
            )
            .column(("j", "capacity"))
            .column(("j", "requires_contract"))
            .expr_as(
                Expr::col(("p", "training_components"))
                    .binary(PgBinOper::GetJsonField, "configuration"),
                "components",
            )
            .column(("p", "platform_share_per_teaching_day"))
            .expr_as(null_jsonb(), "requirements")
            .columns([
                ("req", "qualification_topics"),
                ("req", "teaching_languages"),
                ("req", "document_evidence_required"),
            ])
            .from_as(("private", "copy_source"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("j", "company_internal")).eq(false)),
            )
            .join_as(
                InnerJoin,
                ("private", "job_commission_offers"),
                "p",
                Expr::col(("p", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("p", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("p", "pricing_mode")).eq("role_split")),
            )
            .join_as(
                LeftJoin,
                ("private", "job_matching_requirements"),
                "req",
                Expr::col(("req", "job_id")).equals(("j", "id")),
            )
            .and_where(scalar_field("calendar_actor", "offers"))
            .take()
    }

    pub(super) fn copy_versions() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "lifecycle_version"),
                ("j", "terms_version"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                CrossJoin,
                ("private", "calendar_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "manager")))
            .and_where(Expr::col(("a", "internal")))
            .and_where(Expr::col(("a", "offers")))
            .and_where(super::text_pin(
                Expr::col(("j", "course_run_id")),
                "luminovia.series_target",
            ))
            .take()
    }

    #[test]
    fn course_copy_views_keep_inert_json_positions_and_pricing_configuration() {
        use sea_query::PostgresQueryBuilder;
        let template = copy_template().to_string(PostgresQueryBuilder);
        let offers = copy_offers().to_string(PostgresQueryBuilder);
        let slots = copy_slots().to_string(PostgresQueryBuilder);
        let versions = copy_versions().to_string(PostgresQueryBuilder);
        let data = template.find(r#"AS "data""#).unwrap();
        assert!(template[..data].contains("NULL") && template[..data].contains("jsonb"));
        let title = template.find(r#""t"."title""#).unwrap();
        assert!(data < title);
        assert!(offers.contains("configuration"));
        assert!(offers.contains("NULL") && offers.contains("jsonb"));
        assert!(
            offers.find(r#"AS "requirements""#).unwrap()
                < offers.find(r#""req"."qualification_topics""#).unwrap()
        );
        assert!(slots.contains("overrides_enabled"));
        assert!(versions.contains("luminovia.series_target"));
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, setting_uuid, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let owned_request = Expr::col("actor_id").eq(uid());
        let anchor = super::uuid_array(setting_uuid("luminovia.series_anchor"));
        c.install_built(
            "calendar_",
            path()
                .eq("/rpc/revise_course_series")
                .and(super::active_actor()),
            &[
                (
                    "change",
                    "actor_id,request_id,patterns",
                    "private.course_series_requests",
                    Expr::col("run_ids")
                        .binary(PgBinOper::Contains, anchor)
                        .and(
                            owned_request
                                .clone()
                                .or(scalar_field("calendar_actor", "manager")),
                        ),
                    "select,update(patterns)",
                ),
                (
                    "lock_slots",
                    "id,course_run_id",
                    "public.course_sessions",
                    member("course_run_id", "calendar_details", "id"),
                    "select,update(id)",
                ),
            ],
        )?;

        let internal_manager = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "calendar_actor"))
                .and_where(Expr::col("manager"))
                .and_where(Expr::col("internal"))
                .take(),
        );
        c.install_built(
        "copy_write_",
        path().eq("/rpc/copy_training_course").and(internal_manager),
        &[
            (
                "requests",
                "actor_id,request_id,target_run_id,command",
                "private.training_course_copy_requests",
                owned_request,
                "select,insert",
            ),
            (
                "templates",
                "id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required",
                "public.course_templates",
                Expr::col("owner_organisation_id").is_null()
                    .or(member("owner_organisation_id", "calendar_company", "id")),
                "select,insert(title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)",
            ),
            (
                "topics",
                "template_id,topic_id",
                "public.course_template_topics",
                member("template_id", "copy_source", "template_id").or(
                    super::text_pin(Expr::col("template_id"), "luminovia.series_target"),
                ),
                "select,insert",
            ),
            (
                "overrides",
                "course_session_id,config",
                "private.training_session_delivery",
                member("course_session_id", "calendar_slots", "id"),
                "insert",
            ),
            (
                "tasks",
                "run_id,label,client_visible,updated_by",
                "private.course_preparation_items",
                super::text_pin(Expr::col("run_id"), "luminovia.series_target").and(Expr::col("updated_by").eq(uid())),
                "insert",
            ),
        ],
    )
    }

    #[test]
    fn revision_and_copy_writes_keep_separate_routes_and_row_pins() {
        let mut buffer = Vec::new();
        commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
        let sql = String::from_utf8(buffer).unwrap();
        for marker in [
            "/rpc/revise_course_series",
            "/rpc/copy_training_course",
            "luminovia.series_anchor",
            "array_append",
            " @> ",
            "calendar_slots",
            "luminovia.series_target",
            "grant select,update(patterns) on private.calendar_change",
            "grant insert on private.copy_write_overrides",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
mod write_plan {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let active = super::active_actor();
        let manager = scalar_field("calendar_actor", "manager");
        let internal_manager = Expr::from(
            Query::select()
                .expr(Expr::col("internal").and(Expr::col("manager")))
                .from(("private", "calendar_actor"))
                .take(),
        );
        let company = member("organisation_id", "calendar_company", "id");
        c.install_built(
        "calendar_",
        active.clone().and(path().is_in([
            "/rpc/plan_course_series",
            "/rpc/revise_course_series",
            "/rpc/copy_training_course",
        ])),
        &[
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "membership",
                "organisation_id,user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(Expr::col("removed_at").is_null())
                    .and(super::text_pin(Expr::col("organisation_id"), "luminovia.series_org")),
                "select,update(user_id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(super::text_pin(Expr::col("id"), "luminovia.series_org"))
                    .and(manager.clone().or(member("id", "dashboard_memberships", "organisation_id"))),
                "select,update(id)",
            ),
            (
                "templates",
                "id,owner_organisation_id,exam_required,archived_at,building_block_id,building_block_source_id",
                "public.course_templates",
                manager.clone().or(member("owner_organisation_id", "calendar_company", "id")),
                "select,update(id)",
            ),
            (
                "lock_runs",
                "id,template_id",
                "public.course_runs",
                member("id", "calendar_runs", "id"),
                "select,update(id)",
            ),
            (
                "log",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid())
                    .and(super::text_pin(Expr::col("resource_id"), "luminovia.series_target"))
                    .and(Expr::col("action").is_in([
                        "course.run.saved", "course.class.changed", "course.series.pattern_changed",
                        "course.template.duplicated", "course.run.duplicated",
                    ])),
                "insert",
            ),
            (
                "slots",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                super::text_pin(Expr::col("course_run_id"), "luminovia.series_target").and(
                    Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "course_runs"), "r")
                            .and_where(Expr::col(("r", "id")).equals(("course_sessions", "course_run_id")))
                            .and_where(Expr::col(("r", "published")).not())
                            .and_where(Expr::col(("r", "archived_at")).is_null())
                            .and_where(member("id", "calendar_runs", "id"))
                            .take(),
                    ),
                ),
                "select,insert(course_run_id,starts_at,ends_at),delete",
            ),
        ],
    )?;
        c.install_built(
        "calendar_",
        active.clone().and(path().is_in([
            "/rpc/plan_course_series",
            "/rpc/copy_training_course",
        ])),
        &[
            (
                "new_run",
                "id,template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language",
                "public.course_runs",
                Expr::col("published").not()
                    .and(member("organisation_id", "calendar_company", "id").or(Expr::col("organisation_id").is_null().and(manager.clone())))
                    .and(Expr::col("creation_origin").eq("company").or(manager.clone())),
                "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,published,creation_origin,teaching_language)",
            ),
            (
                "workspace",
                "run_id,contact_id,version",
                "private.course_workspace_settings",
                super::text_pin(Expr::col("run_id"), "luminovia.series_target")
                    .and(internal_manager.clone()),
                "insert",
            ),
            (
                "delivery",
                "course_run_id,defaults,overrides_enabled",
                "private.training_course_delivery",
                super::text_pin(Expr::col("course_run_id"), "luminovia.series_target")
                    .and(internal_manager.clone()),
                "insert",
            ),
        ],
    )?;
        c.install_built(
            "calendar_",
            active.and(path().eq("/rpc/plan_course_series")),
            &[
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    Expr::col("enabled"),
                    "select,update(enabled)",
                ),
                (
                    "classes",
                    "id",
                    "private.course_classes",
                    company.clone(),
                    "select,update(id)",
                ),
                (
                    "presets",
                    "id,revision,archived_at,config",
                    "private.training_operational_presets",
                    member("organisation_id", "calendar_company", "id").and(internal_manager),
                    "select,update(id)",
                ),
                (
                    "contacts",
                    "id",
                    "public.organisation_contacts",
                    Expr::col("archived_at").is_null().and(member(
                        "organisation_id",
                        "calendar_company",
                        "id",
                    )),
                    "select,update(id)",
                ),
                (
                    "assignment",
                    "course_id,organisation_id,class_id,version",
                    "private.course_class_assignments",
                    super::text_pin(Expr::col("course_id"), "luminovia.series_target")
                        .and(member("class_id", "calendar_classes", "id"))
                        .and(member("organisation_id", "calendar_company", "id")),
                    "insert",
                ),
                (
                    "exam",
                    "run_id,required,updated_by",
                    "private.course_exam_settings",
                    super::text_pin(Expr::col("run_id"), "luminovia.series_target")
                        .and(Expr::col("updated_by").eq(uid())),
                    "insert",
                ),
                (
                    "requests",
                    "actor_id,request_id,request_digest,run_ids,organisation_id,time_zone,patterns",
                    "private.course_series_requests",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
            ],
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn planning_writes_keep_route_actor_row_pins_and_grants() {
            let mut output = Vec::new();
            let mut c = Commands::new(&mut output, Some("reader_fixture"));
            commands(&mut c).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for path in [
                "/rpc/plan_course_series",
                "/rpc/revise_course_series",
                "/rpc/copy_training_course",
            ] {
                assert!(sql.contains(path));
            }
            for fragment in [
                "luminovia.series_org",
                "luminovia.series_target",
                "calendar_actor",
                "calendar_company",
                "calendar_runs",
                "insert(course_run_id,starts_at,ends_at),delete",
                "grant select,update(user_id) on private.calendar_membership",
                "grant insert on private.calendar_exam",
                "grant insert on private.calendar_log",
                "grant select,insert on private.calendar_requests",
            ] {
                assert!(sql.contains(fragment), "missing {fragment}");
            }
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("calendar_actor", calendar::calendar_actor()),
    built_view!("calendar_runs", calendar::calendar_runs()),
    built_view!("calendar_receipt", calendar::calendar_receipt()),
    built_view!("calendar_details", calendar::calendar_details()),
    built_view!("calendar_history", calendar::calendar_history()),
    built_view!("calendar_recorded", calendar::calendar_recorded()),
    built_view!("copy_source", copy::copy_source()),
    // These views retain inert JSON columns in their deployed positions.
    built_view!("copy_template", copy::copy_template()),
    built_view!("copy_tasks", copy::copy_tasks()),
    built_view!("copy_slots", copy::copy_slots()),
    built_view!("copy_offers", copy::copy_offers()),
    built_view!("copy_versions", copy::copy_versions()),
];

fn text_pin(column: Expr, name: &'static str) -> Expr {
    column.cast_as("text").eq(setting(name))
}

fn uuid_array(value: Expr) -> Expr {
    Func::cust("pg_catalog.array_append")
        .arg(Expr::val("{}").cast_as("uuid[]"))
        .arg(value)
        .into()
}

fn active_actor() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "calendar_actor"))
            .and_where(Expr::col("active"))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write_plan::commands(c)?;
    write::commands(c)
}
