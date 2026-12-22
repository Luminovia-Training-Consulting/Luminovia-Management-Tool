//! Bind every transient grant to a live Supabase session. Restrict lookups
//! to the hashed proof triplet and never project signing or verification keys.
use super::{Projection, commands::Commands};
use crate::commands::{optional_setting, path, setting_uuid};
use sea_query::{Expr, ExprTrait, Func};

mod read {
    use super::*;
    use crate::commands::uid;
    use sea_query::{
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
    };

    pub(super) fn matching() -> SelectStatement {
        Query::select()
            .columns([
                ("h", "registration_id"),
                ("h", "registration_version"),
                ("h", "resource_link_id"),
                ("h", "portal_origin"),
            ])
            .from_as(("private", "lti_launch_hints"), "h")
            .join_as(
                InnerJoin,
                ("private", "placement_session"),
                "s",
                Expr::col(("s", "id")).equals(("h", "session_id")),
            )
            .and_where(Expr::col(("h", "actor")).eq(uid()))
            .and_where(Expr::col(("h", "expires_at")).gt(now()))
            .and_where(path().eq(CONSUME))
            .and_where(proofs(|field| Expr::col(("h", field))))
            .take()
    }

    pub(super) fn scope() -> SelectStatement {
        let route = || Expr::col(("k", "path"));
        let premium = || Expr::col(("c", "premium"));
        let registration_gate = route()
            .eq(CONSUME)
            .and(Expr::col(("r", "id")).equals(("h", "registration_id")))
            .and(Expr::col(("r", "version")).equals(("h", "registration_version")))
            .or(preparing(route())
                .and(Expr::col(("r", "id")).eq(setting_uuid("luminovia.launch_registration"))));
        let absent_registration = |table| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from(("private", table))
                    .and_where(Expr::col("registration_id").equals(("r", "id")))
                    .take(),
            )
            .not()
        };
        let basic_tool = Expr::col(("r", "ags_enabled"))
            .not()
            .and(Expr::col(("r", "nrps_enabled")).not())
            .and(Expr::col(("r", "deep_link_uri")).is_null())
            .and(Expr::col(("r", "tool_public_key")).is_null())
            .and(absent_registration("lti_ags_lineitems"))
            .and(absent_registration("lti_resource_links"));
        let eligible = route()
            .eq(BEGIN)
            .and(Expr::col(("c", "manager")))
            .and(premium())
            .and(Expr::col(("c", "id")).eq(setting_uuid("luminovia.launch_run")))
            .or(Expr::col(("r", "id"))
                .is_not_null()
                .and(
                    Expr::col(("c", "manager"))
                        .or(Expr::col(("c", "teacher")))
                        .or(Expr::col(("c", "learner"))),
                )
                .and(premium().or(basic_tool)));
        let route_query = Query::select().expr_as(path(), "path").take();
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "organisation_id"),
                ("c", "edition"),
                ("c", "manager"),
                ("c", "teacher"),
                ("c", "learner"),
                ("c", "premium"),
            ])
            .expr_as(Expr::col(("s", "id")), "session_id")
            .column(("k", "path"))
            .expr_as(Expr::col(("r", "id")), "registration")
            .columns([
                ("r", "version"),
                ("h", "resource_link_id"),
                ("h", "portal_origin"),
            ])
            .from_as(("private", "learning_file_context"), "c")
            .join_as(
                CrossJoin,
                ("private", "placement_session"),
                "s",
                Expr::val(true),
            )
            .join_subquery(InnerJoin, route_query, "k", Expr::val(true))
            .join_as(
                LeftJoin,
                ("private", "launch_match"),
                "h",
                route().eq(CONSUME),
            )
            .join_as(
                LeftJoin,
                ("private", "lti_course_registrations"),
                "r",
                Expr::col(("r", "run_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("r", "active")))
                    .and(registration_gate),
            )
            .and_where(Expr::col(("c", "writable")))
            .and_where(eligible)
            .take()
    }

    pub(super) fn registration() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "version"),
                ("r", "client_id"),
                ("r", "login_uri"),
                ("r", "target_uri"),
                ("r", "redirect_uri"),
                ("r", "context_id"),
                ("r", "deep_link_uri"),
            ])
            .expr_as(Expr::col(("r", "tool_public_key")).is_not_null(), "pinned")
            .columns([
                ("r", "ags_enabled"),
                ("r", "nrps_enabled"),
                ("r", "registration_scopes"),
                ("c", "premium"),
                ("c", "manager"),
                ("c", "teacher"),
                ("c", "learner"),
                ("c", "portal_origin"),
                ("c", "resource_link_id"),
            ])
            .from_as(("private", "launch_scope"), "c")
            .join_as(
                InnerJoin,
                ("private", "lti_course_registrations"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("c", "registration"))
                    .and(Expr::col(("r", "version")).equals(("c", "version")))
                    .and(Expr::col(("r", "active"))),
            )
            .take()
    }

    pub(super) fn columns() -> SelectStatement {
        Query::select()
            .column(("m", "id"))
            .from_as(("private", "launch_scope"), "c")
            .join_as(
                InnerJoin,
                ("private", "lti_ags_lineitems"),
                "m",
                Expr::col(("m", "registration_id")).equals(("c", "registration")),
            )
            .and_where(Expr::col(("c", "path")).eq(CONSUME))
            .and_where(Expr::col(("c", "premium")))
            .and_where(Expr::col(("m", "archived_at")).is_null())
            .and_where(Expr::col(("m", "resource_link_id")).eq(Func::coalesce([
                Expr::col(("c", "resource_link_id")),
                Expr::col(("c", "registration")),
            ])))
            .take()
    }
}
mod write {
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
        Expr::col("expires_at").lte(now().add(
            Func::cust("pg_catalog.make_interval").args([0, 0, 0, 0, 0, minutes].map(Expr::val)),
        ))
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("launch_match", read::matching()),
    built_view!("launch_scope", read::scope()),
    built_view!("launch_registration", read::registration()),
    built_view!("launch_columns", read::columns()),
];

const BEGIN: &str = "/rpc/lti_begin_dynamic_registration";
const CONSUME: &str = "/rpc/consume_lti_launch";

fn preparing(route: Expr) -> Expr {
    route.is_in(["/rpc/prepare_lti_launch", "/rpc/prepare_lti_placement"])
}

fn now() -> Expr {
    Func::cust("pg_catalog.clock_timestamp").into()
}

fn proofs(col: impl Fn(&'static str) -> Expr) -> Expr {
    let digest = |pin| {
        Func::cust("pg_catalog.decode")
            .arg(optional_setting(pin))
            .arg("hex")
    };
    col("hint_hash")
        .eq(digest("luminovia.launch_hint"))
        .and(col("message_hash").eq(digest("luminovia.launch_message")))
        .and(col("browser_hash").eq(digest("luminovia.launch_browser")))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
