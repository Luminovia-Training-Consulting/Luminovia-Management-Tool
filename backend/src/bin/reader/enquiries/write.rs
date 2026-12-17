use crate::commands::{Commands, member, path, scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let permission = path()
        .is_in(["/rpc/manage_enquiry", "/rpc/course_creator_draft_action"])
        .and(scalar_field("catalogue_actor", "companies"));
    let enquiry_id = setting("luminovia.enquiry_id");
    c.install_built(
        "intake_write_",
        permission,
        &[
            (
                "rows",
                "id,payload,status,version,responsible_id,organisation_id,course_run_id,updated_at",
                "private.website_enquiries",
                Expr::col("id").cast_as("text").eq(enquiry_id.clone()),
                "select,update(status,version,responsible_id,organisation_id,course_run_id,updated_at)",
            ),
            (
                "receipts",
                "actor_id,request_id,signature,enquiry_id",
                "private.website_enquiry_requests",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            ),
            (
                "events",
                "actor_id,enquiry_id,action,reason",
                "private.website_enquiry_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("enquiry_id").cast_as("text").eq(enquiry_id)),
                "insert",
            ),
            (
                "audit",
                "actor_id,resource_id,action",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").like("enquiry.%")),
                "insert",
            ),
            (
                "jobs",
                "id,course_run_id",
                "public.jobs",
                member("course_run_id", "intake_write_rows", "course_run_id")
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
            (
                "courses",
                "id",
                "public.course_runs",
                member("id", "intake_write_rows", "course_run_id")
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
            (
                "clients",
                "id",
                "public.organisations",
                Expr::col("archived_at").is_null(),
                "select,update(id)",
            ),
            (
                "templates",
                "id",
                "public.course_templates",
                Expr::col("archived_at").is_null()
                    .and(scalar_field("catalogue_actor", "courses")),
                "select,update(id)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intake_write_preserves_enquiry_pin_and_course_scope() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("intake_writer"));
        commands(&mut c).unwrap();
        drop(c);
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("/rpc/manage_enquiry"));
        assert!(sql.contains("/rpc/course_creator_draft_action"));
        assert!(sql.contains("luminovia.enquiry_id"));
        assert!(sql.contains("intake_write_rows"));
        assert!(sql.contains("intake_write_templates"));
        assert!(sql.contains("enquiry.%"));
        assert!(sql.contains("select,insert"));
        assert!(sql.contains(
            "update(status,version,responsible_id,organisation_id,course_run_id,updated_at)"
        ));
        assert!(sql.contains("grant select,update(status,version,responsible_id,organisation_id,course_run_id,updated_at)"));
    }
}
