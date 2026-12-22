//! Scoped account settings and white-label facts. Licence and actor checks
//! are independent of identifiers provided through the HTTP API.
use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

mod personal {
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn academy_personal_actor() -> SelectStatement {
        let expires = Expr::from(Func::cust("pg_catalog.statement_timestamp"))
            .lt(Expr::col(("a", "expires_at")));
        Query::select()
            .column(("a", "id"))
            .from_as(("private", "academy_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .and_where(
                Func::cust("nullif")
                    .arg(Expr::col(("u", "email")))
                    .arg("")
                    .is_not_null(),
            )
            .and_where(
                path().eq("/rpc/academy_personal_settings").or(path()
                    .is_in([
                        "/rpc/academy_save_display_name",
                        "/rpc/academy_save_appearance",
                    ])
                    .and(expires)),
            )
            .take()
    }

    pub(super) fn academy_personal_current() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "display_name"),
                ("p", "locale"),
                ("u", "theme"),
                ("u", "version"),
            ])
            .from_as(("private", "academy_personal_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "account_ui_preferences"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .take()
    }
}
mod reads {
    use crate::commands::{path, setting, setting_uuid};
    use crate::reader_scope::any_role;
    use sea_query::{
        Asterisk, Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement,
        extension::postgres::PgBinOper,
    };

    fn now() -> Expr {
        Func::cust("pg_catalog.statement_timestamp").into()
    }

    fn action() -> Expr {
        setting("luminovia.support_action")
    }

    fn has_roles(id: (&'static str, &'static str)) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", "user_roles"))
                .and_where(Expr::col("user_id").equals(id))
                .take(),
        )
    }

    fn active_auth() -> Expr {
        Expr::col(("u", "banned_until"))
            .is_null()
            .or(Expr::col(("u", "banned_until")).lte(now()))
    }

    fn lower(text: Expr) -> Expr {
        Func::cust("pg_catalog.lower").arg(text).into()
    }

    pub(super) fn academy_exam_target() -> SelectStatement {
        let licensed = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_installation"), "i")
                .and_where(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))
                .and_where(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
                .take(),
        );
        let member = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "client_organisation_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
                .and_where(Expr::col(("m", "removed_at")).is_null())
                .take(),
        );
        let block = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_lecturer_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("o", "id")))
                .and_where(Expr::col(("b", "lecturer_id")).equals(("a", "id")))
                .and_where(Expr::col(("b", "blocked")))
                .take(),
        );
        let instructor = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "academy_course_instructors"), "i")
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "id"))
                        .equals(("i", "claim_id"))
                        .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                        .and(Expr::col(("c", "status")).eq("confirmed")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    Expr::col(("j", "id"))
                        .equals(("c", "job_id"))
                        .and(Expr::col(("j", "course_run_id")).equals(("r", "id"))),
                )
                .and_where(Expr::col(("i", "course_id")).equals(("r", "id")))
                .and_where(Expr::col(("i", "instructor_id")).equals(("a", "id")))
                .and_where(Expr::col(("i", "released_at")).is_null())
                .take(),
        );
        Query::select()
            .column(("r", "id"))
            .expr_as(Expr::col(("a", "id")), "actor_id")
            .from_as(("private", "academy_actor"), "a")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .eq(setting_uuid("luminovia.academy_exam_course"))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("private", "course_exam_settings"),
                "e",
                Expr::col(("e", "run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "required"))),
            )
            .and_where(path().eq("/rpc/academy_student_exam_pdf_options"))
            .and_where(now().lt(Expr::col(("a", "expires_at"))))
            .and_where(licensed)
            .and_where(
                Expr::col(("a", "courses"))
                    .or(Expr::col(("a", "client")).and(member))
                    .or(Expr::col(("a", "teacher")).and(block.not()).and(instructor)),
            )
            .take()
    }

    pub(super) fn academy_support_actor() -> SelectStatement {
        let local_admin = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "r")
                .join_as(
                    InnerJoin,
                    ("public", "role_permissions"),
                    "p",
                    Expr::col(("p", "role")).equals(("r", "role")),
                )
                .and_where(Expr::col(("r", "user_id")).equals(("a", "id")))
                .and_where(Expr::col(("r", "role")).eq("admin"))
                .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
                .take(),
        );
        let licence_release =
            Expr::col(("v", "terms")).binary(PgBinOper::CastJsonField, "release_commit");
        let valid = licence_release
            .clone()
            .eq(Expr::col(("x", "release_commit")))
            .and(now().gte(Expr::col(("v", "starts_at"))))
            .and(now().lt(Expr::col(("v", "expires_at"))));
        let email = Expr::col(("u", "email"));
        let recipient = has_roles(("a", "id")).not().and(active_auth());
        Query::select()
            .columns([("a", "id"), ("i", "installation_id"), ("i", "edition")])
            .expr_as(lower(email.clone()), "email")
            .expr_as(Expr::col(("permission", "local_admin")), "local_admin")
            .expr_as(Func::coalesce([valid, Expr::val(false)]), "licensed")
            .expr_as(licence_release, "release")
            .expr_as(recipient.clone(), "recipient")
            .expr_as(setting_uuid("luminovia.support_grant"), "grant_id")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .join_as(
                CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("private", "installation_verified_licence"),
                "v",
                Expr::col(("v", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "academy_course_access"),
                "x",
                Expr::col(("x", "installation_id")).equals(("i", "installation_id")),
            )
            .join_lateral(
                InnerJoin,
                Query::select().expr_as(local_admin, "local_admin").take(),
                "permission",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).ne("internal"))
            .and_where(path().eq("/rpc/academy_support_access"))
            .and_where(
                Expr::col(("permission", "local_admin")).or(email.is_not_null().and(recipient)),
            )
            .take()
    }

    pub(super) fn academy_support_recipient_lookup() -> SelectStatement {
        let email = lower(Expr::col(("u", "email")));
        Query::select()
            .column(("p", "id"))
            .expr_as(email.clone(), "email")
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
            )
            .join_as(
                CrossJoin,
                ("private", "academy_support_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "local_admin")))
            .and_where(Expr::col(("a", "licensed")))
            .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
            .and_where(Expr::col(("p", "active")))
            .and_where(has_roles(("p", "id")).not())
            .and_where(active_auth())
            .and_where(email.eq(setting("luminovia.support_recipient")))
            .and_where(action().eq("grant"))
            .take()
    }

    fn has_grantee() -> Expr {
        Expr::col(("g", "grantee_id"))
            .equals(("a", "id"))
            .and(Expr::col(("g", "grantee_email")).equals(("a", "email")))
    }

    pub(super) fn academy_support_visible() -> SelectStatement {
        Query::select()
            .column(("g", Asterisk))
            .from_as(("private", "academy_support_grants"), "g")
            .join_as(
                InnerJoin,
                ("private", "academy_support_actor"),
                "a",
                Expr::col(("g", "installation_id")).equals(("a", "installation_id")),
            )
            .and_where(Expr::col(("a", "local_admin")).or(has_grantee()))
            .and_where(
                action()
                    .eq("list")
                    .or(Expr::col(("g", "id")).equals(("a", "grant_id"))),
            )
            .take()
    }

    pub(super) fn academy_support_audit_reads() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "actor_id"), ("r", "accessed_at")])
            .from_as(("private", "academy_support_reads"), "r")
            .join_as(
                InnerJoin,
                ("private", "academy_support_visible"),
                "g",
                Expr::col(("g", "id")).equals(("r", "grant_id")),
            )
            .and_where(action().eq("audit"))
            .take()
    }

    pub(super) fn academy_support_course_facts() -> SelectStatement {
        let live_grant = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "academy_support_visible"), "g")
                .and_where(Expr::col(("g", "course_id")).equals(("c", "id")))
                .and_where(Expr::col(("g", "scope")).eq("course"))
                .and_where(has_grantee())
                .and_where(Expr::col(("g", "revoked_at")).is_null())
                .and_where(Expr::col(("g", "expires_at")).gt(now()))
                .take(),
        );
        Query::select()
            .columns([("c", "id"), ("c", "published")])
            .from_as(("public", "course_runs"), "c")
            .join_as(
                CrossJoin,
                ("private", "academy_support_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.support_course")))
            .and_where(Expr::col(("a", "licensed")))
            .and_where(
                Expr::col(("a", "local_admin"))
                    .and(action().eq("grant"))
                    .or(Expr::col(("a", "recipient"))
                        .and(action().eq("read"))
                        .and(live_grant)),
            )
            .take()
    }

    pub(super) fn academy_support_sessions() -> SelectStatement {
        Query::select()
            .column(("s", "id"))
            .from_as(("private", "academy_support_course_facts"), "c")
            .join_as(
                InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id")).equals(("c", "id")),
            )
            .and_where(action().eq("read"))
            .take()
    }

    pub(super) fn academy_brand_admin() -> SelectStatement {
        let academy_admin = Expr::col(("i", "edition"))
            .ne("internal")
            .and(Expr::col(("act", "admin")))
            .and(Expr::col(("act", "operational")))
            .and(now().lt(Expr::col(("act", "expires_at"))))
            .and(path().is_in([
                "/rpc/save_academy_white_label",
                "/rpc/clear_academy_public_logo",
                "/rpc/clear_academy_pwa_icon",
            ]));
        let internal_admin = Expr::col(("i", "edition"))
            .eq("internal")
            .and(Expr::col(("a", "operational")))
            .and(path().is_in([
                "/rpc/save_academy_white_label",
                "/rpc/clear_academy_public_logo",
            ]))
            .and(crate::reader_scope::confirmed_course_admin(("a", "id")));
        Query::select()
            .columns([("a", "id"), ("i", "installation_id"), ("i", "edition")])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                InnerJoin,
                ("private", "installation_identity"),
                "i",
                Expr::col(("i", "singleton")),
            )
            .join_as(
                LeftJoin,
                ("private", "academy_actor"),
                "act",
                Expr::col(("act", "id")).equals(("a", "id")),
            )
            .and_where(academy_admin.or(internal_admin))
            .take()
    }

    pub(super) fn academy_customer_subject() -> SelectStatement {
        Query::select()
            .column(("o", "id"))
            .from_as(("public", "organisations"), "o")
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .and_where(any_role(&["admin", "owner"]))
            .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.academy_customer_org")))
            .and_where(path().eq("/rpc/academy_customer_setup"))
            .take()
    }

    pub(super) fn academy_customer_contact() -> SelectStatement {
        let available = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "client_organisation_memberships"), "m")
                .join_as(
                    InnerJoin,
                    ("public", "profiles"),
                    "p",
                    Expr::col(("p", "id"))
                        .equals(("m", "user_id"))
                        .and(Expr::col(("p", "active"))),
                )
                .join_as(
                    InnerJoin,
                    ("public", "user_roles"),
                    "r",
                    Expr::col(("r", "user_id"))
                        .equals(("p", "id"))
                        .and(Expr::col(("r", "role")).eq("client")),
                )
                .join_as(
                    InnerJoin,
                    ("auth", "users"),
                    "u",
                    Expr::col(("u", "id")).equals(("p", "id")),
                )
                .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                .and_where(Expr::col(("m", "removed_at")).is_null())
                .and_where(
                    lower(Expr::col(("u", "email")))
                        .eq(lower(setting("luminovia.academy_customer_email"))),
                )
                .take(),
        );
        Query::select()
            .expr_as(available, "available")
            .from_as(("private", "academy_customer_subject"), "o")
            .take()
    }

    #[test]
    fn support_course_scope_pins_identity_and_live_grant() {
        let sql = academy_support_course_facts().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains(r#""g"."grantee_id" = "a"."id""#));
        assert!(sql.contains(r#""g"."grantee_email" = "a"."email""#));
        assert!(sql.contains(r#""g"."revoked_at" IS NULL"#));
        assert!(sql.contains("pg_catalog.statement_timestamp()"));
    }
}
mod write {
    use crate::commands::{Commands, filtered_member, member, path, setting, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn exists(table: &'static str, condition: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(condition)
                .take(),
        )
    }
    fn action() -> Expr {
        setting("luminovia.support_action")
    }
    fn visible(column: &'static str) -> Expr {
        member(column, "academy_support_visible", "id")
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let own = || Expr::col("user_id").eq(uid());
        let active = || Expr::col("id").eq(uid()).and(Expr::col("active"));
        let actor = || Expr::col("actor_id").eq(uid());
        let singleton = || {
            Expr::col("singleton").and(Expr::col("edition").ne("internal").or(path().is_in([
                "/rpc/save_academy_white_label",
                "/rpc/clear_academy_public_logo",
            ])))
        };
        let admin = || exists("academy_support_actor", Expr::col("local_admin"));
        let licensed = || Expr::col("licensed");
        let appearance = "/rpc/academy_save_appearance";
        c.install_built(
            "academy_personal_write_",
            path()
                .is_in(["/rpc/academy_save_display_name", appearance])
                .and(exists("academy_personal_actor", Expr::val(true))),
            &[
                (
                    "installation",
                    "installation_id",
                    "private.installation_identity",
                    singleton(),
                    "select,update(installation_id)",
                ),
                (
                    "account",
                    "id,display_name,locale",
                    "public.profiles",
                    active(),
                    "select,update(display_name,locale)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    own(),
                    "select,update(role)",
                ),
                (
                    "ui",
                    "user_id,theme,version,updated_at",
                    "private.account_ui_preferences",
                    own().and(path().eq(appearance)),
                    "select,insert(user_id),update(theme,version,updated_at)",
                ),
            ],
        )?;
        let own_grant = || Expr::col("grantee_id").eq(uid());
        c.install_built(
            "academy_support_lock_",
            exists("academy_support_actor", Expr::val(true)),
            &[
                (
                    "installation",
                    "installation_id",
                    "private.installation_identity",
                    filtered_member(
                        "installation_id",
                        "academy_support_actor",
                        "installation_id",
                        licensed(),
                    )
                    .and(action().is_in(["read", "grant"])),
                    "select,update(installation_id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    active().and(admin()),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    own().and(admin()),
                    "select,update(role)",
                ),
                (
                    "grant",
                    concat!(
                        "id,grantee_id,grantee_email,granted_by,scope,",
                        "course_id,purpose,duration_minutes,granted_at,",
                        "expires_at,revoked_at,revoked_by",
                    ),
                    "private.academy_support_grants",
                    visible("id").and(
                        action()
                            .eq("audit")
                            .or(action().eq("read").and(own_grant())),
                    ),
                    "select,update(id)",
                ),
            ],
        )?;
        let target = Query::select()
            .columns(["installation_id", "grant_id"])
            .from(("private", "academy_support_actor"))
            .and_where(licensed())
            .take();
        let grantee = Query::select()
            .columns(["id", "email"])
            .from(("private", "academy_support_recipient_lookup"))
            .take();
        let issue = action()
            .eq("grant")
            .and(Expr::col("granted_by").eq(uid()))
            .and(Expr::tuple([Expr::col("installation_id"), Expr::col("id")]).in_subquery(target))
            .and(
                Expr::tuple([Expr::col("grantee_id"), Expr::col("grantee_email")])
                    .in_subquery(grantee),
            )
            .and(
                Expr::col("scope")
                    .eq("installation")
                    .and(Expr::col("course_id").is_null())
                    .or(Expr::col("scope").eq("course").and(member(
                        "course_id",
                        "academy_support_course_facts",
                        "id",
                    ))),
            );
        c.install_built(
            "academy_support_mutate_",
            admin(),
            &[
                (
                    "issue",
                    concat!(
                        "id,installation_id,grantee_id,grantee_email,",
                        "granted_by,scope,course_id,purpose,",
                        "duration_minutes,granted_at,expires_at",
                    ),
                    "private.academy_support_grants",
                    issue,
                    "insert",
                ),
                (
                    "revoke",
                    "id,revoked_at,revoked_by",
                    "private.academy_support_grants",
                    action().eq("revoke").and(visible("id")),
                    "select,update(revoked_at,revoked_by)",
                ),
            ],
        )?;
        let current_grant = own_grant().and(Expr::col("revoked_at").is_null()).and(
            Expr::col("expires_at").gt(sea_query::Func::cust("pg_catalog.statement_timestamp")),
        );
        c.install_built(
            "academy_support_record_",
            action().eq("read").and(exists(
                "academy_support_actor",
                Expr::col("recipient").and(licensed()),
            )),
            &[(
                "read",
                "grant_id,actor_id,accessed_at",
                "private.academy_support_reads",
                actor().and(filtered_member(
                    "grant_id",
                    "academy_support_visible",
                    "id",
                    current_grant,
                )),
                "insert",
            )],
        )?;
        let brand = "/rpc/save_academy_white_label";
        let logo = "/rpc/clear_academy_public_logo";
        let icon = "/rpc/clear_academy_pwa_icon";
        let pin = |route| Expr::col("singleton").and(path().eq(route));
        let resource = || Expr::col("resource_id").is_null();
        let label_audit = Expr::col("action")
            .eq("academy.white_label.changed")
            .and(member(
                "resource_id",
                "academy_brand_admin",
                "installation_id",
            ))
            .or(Expr::col("action")
                .is_in(["academy.branding.changed", "academy.brand_links.changed"])
                .and(resource()));
        let audit = actor().and(
            path()
                .eq(brand)
                .and(label_audit)
                .or(path()
                    .eq(logo)
                    .and(Expr::col("action").eq("academy.logo.changed"))
                    .and(resource()))
                .or(path()
                    .eq(icon)
                    .and(Expr::col("action").eq("academy.pwa_icon.changed"))
                    .and(resource())),
        );
        c.install_built(
            "academy_brand_mutate_",
            exists("academy_brand_admin", Expr::val(true)),
            &[
                (
                    "installation",
                    "installation_id",
                    "private.installation_identity",
                    singleton(),
                    "select,update(installation_id)",
                ),
                (
                    "actor",
                    "id",
                    "public.profiles",
                    active(),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    own(),
                    "select,update(role)",
                ),
                (
                    "name",
                    "version,name,short_name,theme_color",
                    "private.academy_public_branding",
                    pin(brand),
                    "select,update(version,name,short_name,theme_color)",
                ),
                (
                    "links",
                    "version,support_url,privacy_url,legal_url,terms_url",
                    "private.academy_public_brand_links",
                    pin(brand),
                    "select,update(version,support_url,privacy_url,legal_url,terms_url)",
                ),
                (
                    "logo",
                    "version,png,scanner",
                    "private.academy_public_logo",
                    pin(logo),
                    "select(version),update(version,png,scanner)",
                ),
                (
                    "icon",
                    "version,icon_192,icon_512,maskable_512,scanners",
                    "private.academy_pwa_icon",
                    pin(icon),
                    "select(version),update(version,icon_192,icon_512,maskable_512,scanners)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    audit,
                    "insert",
                ),
            ],
        )?;
        let subject = |column| member(column, "academy_customer_subject", "id");
        c.install_built(
            "academy_customer_mutate_",
            exists("academy_customer_subject", Expr::val(true)),
            &[
                (
                    "organisation",
                    "id",
                    "public.organisations",
                    subject("id"),
                    "select,update(id)",
                ),
                (
                    "settings",
                    "organisation_id,revision,settings",
                    "private.academy_customer_settings",
                    subject("organisation_id"),
                    concat!(
                        "select,insert(organisation_id,revision,settings),",
                        "update(revision,settings)",
                    ),
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    actor()
                        .and(Expr::col("action").eq("academy.white_label.changed"))
                        .and(subject("resource_id")),
                    "insert",
                ),
            ],
        )
    }

    #[test]
    fn support_writer_keeps_issue_and_revoke_column_privileges() {
        let mut output = Vec::new();
        commands(&mut Commands::new(
            &mut output,
            Some("academy_support_test"),
        ))
        .unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("academy_support_recipient_lookup"));
        assert!(sql.contains("grant insert on private.academy_support_mutate_issue"));
        assert!(sql.contains(
            "grant select,update(revoked_at,revoked_by) on private.academy_support_mutate_revoke"
        ));
    }
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("academy_personal_actor", personal::academy_personal_actor()),
    built_view!(
        "academy_personal_current",
        personal::academy_personal_current()
    ),
    built_view!("academy_exam_target", reads::academy_exam_target()),
    built_view!("academy_exam_candidates", academy_exam_candidates()),
    built_view!("academy_support_actor", reads::academy_support_actor()),
    built_view!(
        "academy_support_recipient_lookup",
        reads::academy_support_recipient_lookup()
    ),
    built_view!("academy_support_visible", reads::academy_support_visible()),
    built_view!(
        "academy_support_audit_reads",
        reads::academy_support_audit_reads()
    ),
    built_view!(
        "academy_support_course_facts",
        reads::academy_support_course_facts()
    ),
    built_view!(
        "academy_support_sessions",
        reads::academy_support_sessions()
    ),
    built_view!("academy_brand_admin", reads::academy_brand_admin()),
    built_view!(
        "academy_customer_subject",
        reads::academy_customer_subject()
    ),
    built_view!(
        "academy_customer_contact",
        reads::academy_customer_contact()
    ),
];

fn academy_exam_candidates() -> SelectStatement {
    let anti = |schema: &'static str, table: &'static str, alias: &'static str, predicate: Expr| {
        Expr::not(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, table), alias)
                .and_where(predicate)
                .take(),
        ))
    };
    let intake = anti(
        "private",
        "academy_course_material_intake",
        "x",
        Expr::col(("x", "version_id")).equals(("v", "id")).and(
            Expr::col(("x", "run_id"))
                .ne(Expr::col(("a", "id")))
                .or(Expr::col(("x", "purpose")).is_in(["exam_staff", "attendance_evidence"])),
        ),
    );
    let resource = Expr::not(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_resources"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "q",
                Expr::col(("q", "id")).equals(("r", "version_id")),
            )
            .and_where(Expr::col(("q", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .take(),
    ));
    let exam = Expr::not(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "q",
                Expr::col(("q", "id")).equals(("e", "version_id")),
            )
            .and_where(Expr::col(("q", "document_id")).equals(("d", "id")))
            .and_where(
                Expr::col(("e", "run_id"))
                    .ne(Expr::col(("a", "id")))
                    .or(Expr::col(("e", "audience")).ne("students")),
            )
            .take(),
    ));
    let current_exam = anti(
        "private",
        "course_exam_documents",
        "e",
        Expr::col(("e", "run_id"))
            .equals(("a", "id"))
            .and(Expr::col(("e", "version_id")).equals(("v", "id")))
            .and(Expr::col(("e", "removed_at")).is_null()),
    );
    let scanner = Expr::from(
        sea_query::Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))),
    );
    Query::select()
        .columns([("v", "id")])
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("v", "version"), ("v", "created_at")])
        .from_as(("private", "academy_exam_target"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "uploaded_by")).equals(("a", "actor_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(
            sea_query::extension::postgres::PgBinOper::Regex,
            "^[0-9a-f]{64}$",
        ))
        .and_where(Expr::from(sea_query::Func::cust("NULLIF").arg(scanner).arg("")).is_not_null())
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "actor_id")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("a", "actor_id")))
        .and_where(anti(
            "private",
            "learning_file_fences",
            "f",
            Expr::col(("f", "id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "support_attachments",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "accounting_customer_invoices",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "accounting_customer_credit_notes",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(intake)
        .and_where(resource)
        .and_where(exam)
        .and_where(current_exam)
        .take()
}
