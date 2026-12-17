use crate::commands::{Commands, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

fn member_scalar(relation: &'static str, field: &'static str, filter: Expr) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(field)
                .from(("private", relation))
                .and_where(filter)
                .take()
                .into(),
        ),
    )
}

fn route_is(route: &'static str) -> Expr {
    exists_relation("lti_placement_scope", Expr::col("route").eq(route))
}
fn exists_relation(relation: &'static str, filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", relation))
            .and_where(filter)
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let writable = exists_relation(
        "lti_placement_scope",
        Expr::col("writable").and(Expr::col("route").is_in([
            "/rpc/save_course_lti_tool",
            "/rpc/lti_deep_link_review",
            "/rpc/configure_course_lti_advantage",
            "/rpc/configure_course_lti_ags",
            "/rpc/configure_course_lti_deep_link",
        ])),
    );
    c.install_built(
        "placement_",
        writable,
        &[
            (
                "lock_course",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .eq(scalar_field("lti_placement_scope", "id"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "lock_actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "lock_roles",
                "user_id,role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("resource_id").eq(scalar_field("lti_placement_scope", "id")))
                    .and(Expr::col("action").is_in([
                        "course.lti_registration_saved",
                        "course.lti_advantage_configured",
                        "course.lti_ags_configured",
                        "course.lti_deep_link_configured",
                        "course.lti_resource_published",
                        "course.lti_resource_withdrawn",
                    ])),
                "insert",
            ),
        ],
    )?;

    c.install_built("placement_", route_is("/rpc/save_course_lti_tool"), &[
        ("save", "id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active,version", "private.lti_course_registrations",
            Expr::col("run_id").eq(scalar_field("lti_placement_scope", "id")).and(Expr::col("id").eq(scalar_field("lti_placement_scope", "key"))),
            "select,insert(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active),update(title,login_uri,redirect_uri,target_uri,active,version)"),
    ])?;

    c.install_built(
        "placement_",
        exists_relation(
            "lti_placement_scope",
            Expr::col("route").is_in([
                "/rpc/configure_course_lti_advantage",
                "/rpc/configure_course_lti_ags",
                "/rpc/configure_course_lti_deep_link",
            ]),
        ),
        &[(
            "configure",
            "id,run_id,tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version",
            "private.lti_course_registrations",
            Expr::col("id")
                .eq(scalar_field("lti_placement_scope", "key"))
                .and(Expr::col("run_id").eq(scalar_field("lti_placement_scope", "id"))),
            "select,update(tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version)",
        )],
    )?;

    let review = route_is("/rpc/lti_deep_link_review");
    let stage_id = scalar_field("placement_stage", "id");
    let registration_id = scalar_field("placement_stage", "registration_id");
    c.install_built(
        "placement_",
        review,
        &[
            (
                "pin",
                "id",
                "private.lti_course_registrations",
                Expr::col("id").eq(registration_id.clone()),
                "select,update(id)",
            ),
            (
                "withdraw",
                "id,active",
                "private.lti_resource_links",
                Expr::col("id").eq(member_scalar(
                    "lti_placement_scope",
                    "key",
                    Expr::col("intent").eq("withdraw"),
                )),
                "select,update(active)",
            ),
            (
                "resource",
                "id,registration_id,title,target_uri,custom,active",
                "private.lti_resource_links",
                Expr::col("id")
                    .eq(stage_id.clone())
                    .and(Expr::col("registration_id").eq(registration_id.clone())),
                "select",
            ),
            (
                "publish",
                "id,registration_id,title,target_uri,custom",
                "private.lti_resource_links",
                Expr::col("id")
                    .eq(stage_id)
                    .and(Expr::col("registration_id").eq(registration_id))
                    .and(scalar_field("lti_placement_scope", "intent").eq("publish")),
                "insert",
            ),
            (
                "line",
                "registration_id,id,resource_link_id,label,score_maximum,resource_id,tag",
                "private.lti_ags_lineitems",
                Expr::col("registration_id")
                    .eq(member_scalar(
                        "placement_stage",
                        "registration_id",
                        Expr::col("ags_enabled"),
                    ))
                    .and(Expr::col("id").eq(Expr::col("resource_link_id")))
                    .and(Expr::col("id").eq(member_scalar(
                        "lti_placement_scope",
                        "key",
                        Expr::col("intent").eq("publish"),
                    ))),
                "insert",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_writes_keep_routes_pins_and_grants() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("placement_writer"));
        commands(&mut c).unwrap();
        drop(c);
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("lti_placement_scope"));
        assert!(sql.contains("placement_stage"));
        assert!(sql.contains("/rpc/lti_deep_link_review"));
        assert!(sql.contains("course.lti_resource_withdrawn"));
        assert!(sql.contains(
            "insert(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active)"
        ));
        assert!(
            sql.contains("update(tool_public_key,ags_enabled,nrps_enabled,deep_link_uri,version)")
        );
        assert!(sql.contains("insert"));
    }
}
