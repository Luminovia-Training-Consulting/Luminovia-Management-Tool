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
