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
