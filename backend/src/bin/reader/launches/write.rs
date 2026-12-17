use super::*;
use crate::commands::{member, scalar_field, uid};
use sea_query::Query;
use std::io::{self, Write};

const SCOPE: &str = "launch_scope";

fn scope_expr(value: Expr, filter: Expr) -> Expr {
    Expr::from(
        Query::select()
            .expr(value)
            .from(("private", SCOPE))
            .and_where(filter)
            .take(),
    )
}

fn scope_gate(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", SCOPE))
            .and_where(predicate)
            .take(),
    )
}

fn select_scope(fields: &[&'static str], filter: Expr) -> sea_query::SelectStatement {
    Query::select()
        .columns(fields.iter().copied())
        .from(("private", SCOPE))
        .and_where(filter)
        .take()
}

fn expires_by(minutes: i32) -> Expr {
    Expr::col("expires_at").lte(
        now().add(
            Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 0, minutes].map(Expr::val)),
        ),
    )
}

fn scoped(col: &'static str, field: &'static str) -> Expr {
    Expr::col(col).eq(scalar_field(SCOPE, field))
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let own = || Expr::col("actor").eq(uid());
    let account = || Expr::col("id").eq(uid());
    let archived = || Expr::col("archived_at").is_null();
    let elapsed = || Expr::col("expires_at").lte(now());
    let premium = || Expr::col("premium");
    let senior = || Expr::col("manager").or(Expr::col("teacher"));
    let route = || Expr::col("path");
    let registration = || scoped("registration_id", "registration");
    let organisation = || scoped("organisation_id", "organisation_id");
    let link: Expr = Expr::case(route().eq(CONSUME), Expr::col("resource_link_id"))
        .finally(setting_uuid("luminovia.launch_link"))
        .into();
    let link_scope = Expr::col("active")
        .and(Expr::col("registration_id").eq(scope_expr(Expr::col("registration"), premium())))
        .and(Expr::col("id").eq(scope_expr(link, Expr::val(true))));
    c.install_built(
        "launch_lock_",
        scope_gate(Expr::val(true)),
        &[
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                scoped("id", "id").and(archived()),
                "select,update(id)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                Expr::col("singleton").and(Expr::col("enabled")),
                "select,update(singleton)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                scoped("id", "organisation_id").and(archived()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                organisation()
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "account",
                "id",
                "auth.users",
                account(),
                "select,update(id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                account().and(Expr::col("active")),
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
                "client",
                "organisation_id,user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("removed_at").is_null())
                    .and(organisation()),
                "select,update(organisation_id)",
            ),
            (
                "tool",
                "id",
                "private.lti_course_registrations",
                Expr::col("active").and(scoped("id", "registration")),
                "select,update(id)",
            ),
            (
                "link",
                "id,registration_id,target_uri,custom",
                "private.lti_resource_links",
                link_scope,
                "select,update(id)",
            ),
        ],
    )?;
    c.install_built("launch_begin_",scope_gate(route().eq(BEGIN).and(premium()).and(Expr::col("manager"))),&[
        ("remove","run_id","private.lti_registration_grants",scoped("run_id","id").and(own().or(elapsed())),"select,delete"),
        ("grant","token_hash,run_id,actor,session_id,provider_origin,jwks_uri,verification_key,allow_roster,allow_grades,expires_at",
        "private.lti_registration_grants",scoped("run_id","id").and(own()).and(scoped("session_id","session_id")).and(expires_by(15)),"insert"),
    ])?;
    let qualified = Expr::from(
        Query::select()
            .expr(
                premium()
                    .and(senior())
                    .and(Expr::col("pinned"))
                    .and(Expr::col("deep_link_uri").is_not_null()),
            )
            .from(("private", "launch_registration"))
            .take(),
    );
    let portal = || Expr::col("portal_origin");
    let resource = || Expr::col("resource_link_id");
    let hint = own()
        .and(
            Expr::tuple([
                Expr::col("registration_id"),
                Expr::col("registration_version"),
                Expr::col("session_id"),
            ])
            .in_subquery(select_scope(
                &["registration", "version", "session_id"],
                Expr::val(true),
            )),
        )
        .and(expires_by(5))
        .and(
            portal()
                .is_null()
                .and(scope_expr(
                    Expr::col("teacher").or(Expr::col("learner")),
                    Expr::val(true),
                ))
                .or(portal()
                    .is_not_null()
                    .and(resource().is_null())
                    .and(qualified)),
        )
        .and(
            resource()
                .is_null()
                .or(member("resource_link_id", "launch_lock_link", "id")),
        );
    c.install_built("launch_prepare_",scope_gate(preparing(route())),&[
        ("remove","registration_id","private.lti_launch_hints",registration().and(own().or(elapsed())),"select,delete"),
        ("hint","hint_hash,message_hash,browser_hash,registration_id,registration_version,actor,session_id,expires_at,resource_link_id,portal_origin",
        "private.lti_launch_hints",hint,"insert"),
    ])?;
    let selection_scope = premium().and(senior());
    let selection = own()
        .and(
            Expr::tuple([
                Expr::col("registration_id"),
                Expr::col("registration_version"),
                Expr::col("session_id"),
                portal(),
            ])
            .in_subquery(select_scope(
                &["registration", "version", "session_id", "portal_origin"],
                selection_scope.clone(),
            )),
        )
        .and(expires_by(15));
    let purge = Expr::col("registration_id")
        .eq(scope_expr(
            Expr::col("registration"),
            portal().is_not_null().and(selection_scope),
        ))
        .and(elapsed());
    c.install_built("launch_consume_",scope_gate(route().eq(CONSUME)),&[
        ("hint","registration_id","private.lti_launch_hints",own().and(Expr::col("session_id").eq(scalar_field("placement_session","id")))
            .and(Expr::col("expires_at").gt(now())).and(proofs(Expr::col)),"select,delete"),
        ("expire","registration_id","private.lti_launch_replay",registration().and(elapsed()),"select,delete"),
        ("replay","registration_id,nonce_hash,state_hash,expires_at","private.lti_launch_replay",registration().and(expires_by(30)),"insert"),
        ("purge","registration_id","private.lti_deep_link_selections",purge,"select,delete"),
        ("selection","data_hash,registration_id,registration_version,actor,session_id,portal_origin,expires_at","private.lti_deep_link_selections",selection,"insert"),
        ("subject","registration_id,user_id,subject_id","private.lti_subjects",registration().and(Expr::col("user_id").eq(uid())),"select,insert(registration_id,user_id)"),
    ])
}

#[test]
fn launch_writes_bind_session_proof_and_expiry() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("launch_test"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("luminovia.launch_browser"));
    assert!(sql.contains("placement_session"));
    assert!(sql.contains("make_interval(0, 0, 0, 0, 0, 5)"));
    assert!(sql.contains(
        "grant select,insert(registration_id,user_id) on private.launch_consume_subject"
    ));
}
