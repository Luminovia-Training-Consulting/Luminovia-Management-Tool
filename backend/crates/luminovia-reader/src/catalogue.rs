//! Account, company and course record facts. The target key and actor are
//! derived separately to keep the actor stable across nested writes.
use super::{Projection, commands::Commands};
use sea_query::{Expr, Query};

mod directory {
    //! Catalogue actor capabilities and account/company directory facts.
    use crate::commands::setting_uuid;
    use crate::reader_scope::grant;
    use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    fn role(role_name: &'static str) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq(role_name))
                .take(),
        )
    }

    pub(super) fn catalogue_actor() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("a", "id")), "id")
            .expr_as(Expr::col(("a", "manager")), "jobs")
            .expr_as(Expr::col(("i", "enabled")), "lms")
            .expr_as(grant("users.manage"), "users")
            .expr_as(grant("users.roles.manage"), "roles")
            .expr_as(grant("qualifications.verify"), "verify")
            .expr_as(grant("organisations.manage"), "companies")
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(role("admin"), "admin")
            .expr_as(role("management"), "management")
            .expr_as(role("owner"), "owner")
            .expr_as(setting_uuid("luminovia.catalogue_id"), "target")
            .from_as(("private", "market_actor"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .take()
    }

    pub(super) fn company_directory() -> SelectStatement {
        let staff = grant("organisations.manage");
        let staff_only = |sub: SelectStatement| {
            Expr::case(staff.clone(), Expr::SubQuery(None, Box::new(sub.into())))
        };
        let active_contact = || {
            Query::select()
                .from_as(("public", "organisation_contacts"), "c")
                .and_where(Expr::col(("c", "organisation_id")).equals(("o", "id")))
                .and_where(Expr::col(("c", "archived_at")).is_null())
                .order_by(("c", "created_at"), Order::Asc)
                .order_by(("c", "id"), Order::Asc)
                .limit(1)
                .take()
        };
        let contact_count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from_as(("public", "organisation_contacts"), "c")
            .and_where(Expr::col(("c", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("c", "archived_at")).is_null())
            .take();
        let mut primary_contact_email = active_contact();
        primary_contact_email.expr(
            Func::cust("nullif")
                .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("c", "email"))))
                .arg(""),
        );
        let mut primary_contact_name = active_contact();
        primary_contact_name.column(("c", "name"));
        let active_course_count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .take();
        let active_order_count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from_as(("private", "client_course_requests"), "q")
            .and_where(Expr::col(("q", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("q", "status")).is_in(["submitted", "published"]))
            .take();
        let active_contract_count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from_as(("private", "organisation_contract_files"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("f", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("f", "version_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("f", "version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "organisation_contract_reviews"),
                "rev",
                Expr::col(("rev", "document_id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("f", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("f", "retained_at")).is_not_null())
            .and_where(Expr::col(("d", "kind")).eq("organisation_contract"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("v", "version")).eq(1))
            .and_where(Expr::col(("v", "sha256")).equals(("f", "expected_sha256")))
            .and_where(Expr::from(Func::coalesce([
                Expr::col(("rev", "approved")),
                Expr::col(("f", "shared_with_company")).not(),
            ])))
            .and_where(
                Expr::col(("rev", "valid_until"))
                    .is_null()
                    .or(Expr::col(("rev", "valid_until")).gte(
                        Expr::from(
                            Func::cust("pg_catalog.timezone")
                                .arg(Func::coalesce([
                                    Expr::col(("o", "time_zone")),
                                    Expr::val("UTC"),
                                ]))
                                .arg(Func::cust("pg_catalog.statement_timestamp")),
                        )
                        .cast_as("date"),
                    )),
            )
            .take();
        let member_count = Query::select()
            .expr(Func::count(Expr::col(Asterisk)).cast_as("bigint"))
            .from_as(("public", "client_organisation_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .take();
        let lms_enabled = Query::select()
            .expr(Expr::col(("p", "enabled")).and(Expr::col(("p", "activation"))))
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
            .take();
        let delivery = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "delivery_scope"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "reader_customer_runs"),
                    "r",
                    Expr::col(("r", "id")).equals(("s", "id")),
                )
                .and_where(Expr::col(("s", "organisation_id")).equals(("o", "id")))
                .and_where(
                    Expr::col(("s", "manager"))
                        .or(Expr::col(("s", "client")))
                        .or(Expr::col(("s", "teacher")))
                        .or(Expr::col(("s", "learner"))),
                )
                .take(),
        );
        let released_course = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_runs"), "r")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "reader_customer_runs"),
                    "released",
                    Expr::col(("released", "id")).equals(("r", "id")),
                )
                .and_where(Expr::col(("r", "organisation_id")).equals(("o", "id")))
                .and_where(
                    grant("courses.manage").or(exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "reader_lms_clients"), "x")
                            .and_where(Expr::col(("x", "organisation_id")).equals(("o", "id")))
                            .take(),
                    )),
                )
                .take(),
        );
        Query::select()
            .columns([
                ("o", "id"),
                ("o", "name"),
                ("o", "country"),
                ("o", "time_zone"),
                ("o", "industry"),
                ("o", "city"),
                ("o", "tags"),
                ("o", "archived_at"),
            ])
            .expr_as(staff_only(contact_count), "contact_count")
            .expr_as(staff_only(primary_contact_email), "primary_contact_email")
            .expr_as(staff_only(primary_contact_name), "primary_contact_name")
            .expr_as(staff_only(active_course_count), "active_course_count")
            .expr_as(staff_only(active_order_count), "active_order_count")
            .expr_as(staff_only(active_contract_count), "active_contract_count")
            .expr_as(staff_only(member_count), "member_count")
            .expr_as(
                Expr::case(
                    staff.clone(),
                    Expr::from(Func::coalesce([
                        Expr::SubQuery(None, Box::new(lms_enabled.into())),
                        Expr::val(false),
                    ])),
                ),
                "lms_enabled",
            )
            .from_as(("public", "organisations"), "o")
            .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
            .and_where(exists(
                Query::select()
                    .column("operational")
                    .from(("private", "reader_identity"))
                    .and_where(Expr::col("operational"))
                    .take(),
            ))
            .and_where(staff.or(delivery).or(released_course))
            .take()
    }

    pub(super) fn company_directory_memberships() -> SelectStatement {
        Query::select()
            .columns([("m", "user_id"), ("m", "organisation_id")])
            .from_as(("public", "client_organisation_memberships"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_identity"),
                "a",
                Expr::col(("a", "operational")),
            )
            .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(
                Expr::col(("a", "id"))
                    .equals(("m", "user_id"))
                    .or(grant("users.roles.manage")),
            )
            .take()
    }

    pub(super) fn company_directory_contacts() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "organisation_id"),
                ("c", "name"),
                ("c", "position"),
                ("c", "email"),
                ("c", "phone"),
                ("c", "notes"),
                ("c", "archived_at"),
            ])
            .from_as(("public", "organisation_contacts"), "c")
            .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
            .and_where(grant("organisations.manage"))
            .take()
    }

    pub(super) fn company_directory_notes() -> SelectStatement {
        Query::select()
            .columns(["organisation_id", "private_notes"])
            .from(("public", "organisation_private_details"))
            .and_where(crate::commands::path().eq("/rpc/organisation_directory"))
            .and_where(grant("organisations.manage"))
            .take()
    }

    pub(super) fn catalogue_people() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "display_name"),
                ("p", "locale"),
                ("p", "time_zone"),
                ("p", "active"),
            ])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "catalogue_actor"),
                "a",
                Expr::col(("a", "target"))
                    .equals(("p", "id"))
                    .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id")))),
            )
            .and_where(Expr::col(("a", "roles")))
            .and_where(Expr::col(("a", "users")).or(Expr::col(("a", "verify"))))
            .take()
    }

    pub(super) fn catalogue_roles() -> SelectStatement {
        Query::select()
            .column(("r", "role"))
            .from_as(("public", "user_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "catalogue_people"),
                "p",
                Expr::col(("p", "id")).equals(("r", "user_id")),
            )
            .take()
    }
}
mod facts {
    //! Company, lecturer and takeover facts used by catalogue administration.
    use crate::commands::scalar_field;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn catalogue_topics() -> SelectStatement {
        Query::select()
            .columns([("t", "topic_id"), ("t", "verified")])
            .from_as(("public", "lecturer_topics"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("private", "catalogue_people"),
                "p",
                Expr::col(("p", "id")).equals(("t", "user_id")),
            )
            .and_where(scalar_field("catalogue_actor", "verify"))
            .take()
    }
    pub(super) fn catalogue_company() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("c", "name"),
                ("c", "country"),
                ("c", "time_zone"),
                ("c", "industry"),
                ("c", "city"),
                ("c", "tags"),
                ("c", "archived_at"),
                ("n", "private_notes"),
            ])
            .from_as(("public", "organisations"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "catalogue_actor"),
                "a",
                Expr::col(("a", "target"))
                    .equals(("c", "id"))
                    .and(Expr::col(("a", "companies"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisation_private_details"),
                "n",
                Expr::col(("n", "organisation_id")).equals(("c", "id")),
            )
            .take()
    }
    pub(super) fn catalogue_visibility() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("d", "lead_hours")), "default_hours")
            .columns([("p", "mode"), ("p", "lead_hours"), ("p", "revision")])
            .from_as(("private", "catalogue_company"), "c")
            .join_as(
                JoinType::CrossJoin,
                ("private", "assignment_customer_policy"),
                "d",
                sea_query::Condition::all(),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "organisation_assignment_customer_policies"),
                "p",
                Expr::col(("p", "organisation_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("c", "archived_at")).is_null())
            .and_where(scalar_field("catalogue_actor", "jobs"))
            .take()
    }
    pub(super) fn catalogue_licence() -> SelectStatement {
        let one_member = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                .take(),
        );
        let no_other = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "other")
                .and_where(Expr::col(("other", "organisation_id")).ne(Expr::col(("o", "id"))))
                .take(),
        )
        .not();
        Query::select()
            .columns([
                ("o", "id"),
                ("p", "enabled"),
                ("p", "activation"),
                ("p", "self_service"),
                ("p", "version"),
            ])
            .expr_as(
                Expr::col(("a", "companies"))
                    .and(Expr::col(("a", "admin")).or(Expr::col(("a", "management")))),
                "staff",
            )
            .from_as(("private", "catalogue_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_premium_settings"),
                "p",
                Expr::col(("p", "organisation_id")).equals(("o", "id")),
            )
            .and_where(Expr::col(("a", "lms")))
            .and_where(
                Expr::col(("a", "companies"))
                    .and(Expr::col(("a", "admin")).or(Expr::col(("a", "management"))))
                    .or(one_member.and(no_other)),
            )
            .take()
    }
    pub(super) fn takeover_people() -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "lecturer_takeover_exemptions"), "e")
                        .and_where(Expr::col(("e", "lecturer_id")).equals(("p", "id")))
                        .take(),
                ),
                "exempt",
            )
            .from_as(("private", "catalogue_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "owner"))))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                    .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ))
            .take()
    }
    pub(super) fn takeover_companies() -> SelectStatement {
        Query::select()
            .column(("o", "id"))
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "organisation_takeover_exemptions"), "e")
                        .and_where(Expr::col(("e", "organisation_id")).equals(("o", "id")))
                        .take(),
                ),
                "exempt",
            )
            .from_as(("private", "catalogue_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "owner"))))
            .take()
    }
    pub(super) fn other_active_admin() -> SelectStatement {
        Query::select()
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "user_roles"), "u")
                        .join_as(
                            JoinType::InnerJoin,
                            ("public", "profiles"),
                            "p",
                            Expr::col(("p", "id"))
                                .equals(("u", "user_id"))
                                .and(Expr::col(("p", "active"))),
                        )
                        .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
                        .and_where(Expr::col(("u", "user_id")).ne(Expr::col(("a", "target"))))
                        .take(),
                ),
                "available",
            )
            .from_as(("private", "catalogue_actor"), "a")
            .and_where(Expr::col(("a", "roles")))
            .take()
    }
}
mod write_company {
    use super::{Commands, actor_check};
    use crate::commands::{scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let actor_exists = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "catalogue_actor"))
                .take(),
        );
        c.install_built(
            "catalogue_lock_",
            actor_exists.clone(),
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
                    "role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(role)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").is_in([
                            "knowledge.category_saved",
                            "taxonomy.created",
                            "taxonomy.updated",
                            "taxonomy.archived",
                            "taxonomy.restored",
                            "training_block.module_qualification",
                            "account.api_token_issued",
                            "account.api_token_revoked",
                            "account.api_access_changed",
                            "account.roles_changed",
                            "company.participant_placement_saved",
                            "client.membership_added",
                            "user.activated",
                            "user.deactivated",
                            "assignment.takeover_exemption_changed",
                            "course.visibility.changed",
                            "catalogue.json.saved",
                            "qualification.expertise_selection_changed",
                            "account.profile_updated",
                            "organisation.saved",
                            "organisation.contact.saved",
                            "assignment.customer_visibility_changed",
                            "company.lms_activation",
                            "company.lms_delegation",
                            "company.premium.updated",
                            "company.premium.conflict",
                            "company.premium.unchanged",
                        ])),
                    "insert",
                ),
                (
                    "receipts",
                    "actor_id,request_id,request_digest",
                    "private.course_catalogue_json_receipts",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
            ],
        )?;

        let actor = |field| scalar_field("catalogue_actor", field);
        let company = Query::select()
            .column("id")
            .from(("private", "catalogue_org_company"))
            .take();
        let active_company = Query::select()
            .column("id")
            .from(("private", "catalogue_org_company"))
            .and_where(Expr::col("archived_at").is_null())
            .take();
        let staff_licence = Query::select()
            .column("id")
            .from(("private", "catalogue_licence"))
            .and_where(Expr::col("staff"))
            .take();
        c.install_built("catalogue_org_", actor("companies"), &[
        ("company", "id,name,country,time_zone,industry,city,tags,archived_at", "public.organisations", Expr::col("id").eq(actor("target")), "select,insert,update(name,country,time_zone,industry,city,tags,archived_at)"),
        ("contacts", "id,organisation_id,name,position,email,phone,notes,archived_at", "public.organisation_contacts", Expr::col("organisation_id").in_subquery(company.clone()), "select,insert,update(name,position,email,phone,notes,archived_at)"),
        ("notes", "organisation_id,private_notes", "public.organisation_private_details", Expr::col("organisation_id").in_subquery(company), "select,insert,update(private_notes)"),
        ("policy", "organisation_id,mode,lead_hours,revision", "private.organisation_assignment_customer_policies", actor("jobs").and(Expr::col("organisation_id").in_subquery(active_company)), "select,insert,update(mode,lead_hours,revision)"),
        ("history", "actor_id,request_id,organisation_id,requested_enabled,expected_version,result", "private.company_premium_commands", Expr::col("actor_id").eq(uid()).and(actor_check(Expr::col("admin").or(Expr::col("management")))), "select,insert"),
        ("events", "actor_id,organisation_id,request_id,previous_enabled,requested_enabled,previous_version,expected_version,result", "private.company_premium_audit", Expr::col("actor_id").eq(uid()).and(Expr::col("organisation_id").in_subquery(staff_licence)), "insert"),
    ])?;

        let licence = Query::select()
            .column("id")
            .from(("private", "catalogue_licence"))
            .take();
        let staff_licence = Query::select()
            .column("id")
            .from(("private", "catalogue_licence"))
            .and_where(Expr::col("staff"))
            .take();
        c.install_built("catalogue_lms_", actor_exists, &[
        ("platform", "enabled", "private.platform_lms_settings", Expr::col("enabled"), "select,update(enabled)"),
        ("company", "id", "public.organisations", Expr::col("id").in_subquery(licence.clone()), "select,update(id)"),
        ("membership", "organisation_id", "public.client_organisation_memberships", Expr::col("user_id").eq(uid()).and(Expr::col("removed_at").is_null()).and(Expr::col("organisation_id").eq(actor("target"))), "select,update(organisation_id)"),
        ("settings", "organisation_id,enabled,activation,self_service,version,updated_by,updated_at,webhook_access_epoch", "private.company_premium_settings", Expr::col("organisation_id").in_subquery(licence), "select,insert(organisation_id),update(activation,version,updated_by,updated_at,webhook_access_epoch)"),
        ("entitled", "organisation_id,enabled,version,self_service,updated_by,updated_at,webhook_access_epoch", "private.company_premium_settings", Expr::col("organisation_id").in_subquery(staff_licence), "select,update(enabled,self_service,version,updated_by,updated_at,webhook_access_epoch)"),
    ])?;
        Ok(())
    }
}
mod write_roles {
    use super::actor_check;
    use crate::{
        commands::{Commands, filtered_member, member, path, scalar_field, setting, uid},
        reader_scope::grant,
    };
    use sea_query::{Expr, ExprTrait, Query};

    fn subject() -> Expr {
        scalar_field("catalogue_actor", "target")
    }

    fn company() -> Expr {
        member("organisation_id", "grant_place_company", "id")
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let identity = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational"))
                .take(),
        );
        c.install_built(
            "table_input_",
            path().eq("/rpc/import_table_row").and(identity),
            &[(
                "receipts",
                "actor_id,row_key,fingerprint",
                "private.table_import_receipts",
                Expr::col("actor_id").eq(uid()),
                "select,insert",
            )],
        )?;

        let role_route = || path().eq("/rpc/set_account_roles_checked");
        let companies = Expr::col("archived_at").is_null().and(
            actor_check(Expr::col("companies").or(Expr::col("courses")))
                .or(grant("finance.gross.read"))
                .or(filtered_member(
                    "id",
                    "grant_edit_memberships",
                    "organisation_id",
                    Expr::col("removed_at").is_null(),
                )),
        );
        let slots = Expr::col("released_at").is_null().and(
            Expr::col("claim_id").in_subquery(
                Query::select()
                    .column("id")
                    .from(("public", "job_claims"))
                    .and_where(Expr::col("lecturer_id").eq(uid()))
                    .and_where(Expr::col("status").eq("confirmed"))
                    .take(),
            ),
        );
        c.install_built(
            "grant_edit_",
            role_route().and(scalar_field("catalogue_actor", "roles")),
            &[
                (
                    "profiles",
                    "id,active,luminovia_user_id",
                    "public.profiles",
                    Expr::col("id").eq(subject()),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id").eq(subject()),
                    "select,insert,delete",
                ),
                (
                    "memberships",
                    "user_id,organisation_id,removed_at",
                    "public.client_organisation_memberships",
                    Expr::col("user_id").eq(subject()),
                    "select,insert,update(removed_at)",
                ),
                (
                    "companies",
                    "id",
                    "public.organisations",
                    companies,
                    "select,update(id)",
                ),
                (
                    "slots",
                    "claim_id,ends_at",
                    "public.assignment_sessions",
                    slots,
                    "select",
                ),
            ],
        )?;

        let place = role_route()
            .and(actor_check(
                Expr::col("roles")
                    .and(Expr::col("courses"))
                    .and(Expr::col("id").ne(Expr::col("target"))),
            ))
            .and(scalar_field("reader_installation", "enabled"));
        c.install_built("grant_place_", place, &[
        ("company", "id", "public.organisations", Expr::col("id").cast_as("text").eq(setting("luminovia.participant_org")).and(Expr::col("archived_at").is_null()), "select,update(id)"),
        ("options", "id", "private.course_classes", company(), "select,update(id)"),
        ("membership", "organisation_id,user_id,version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id,class_id", "private.company_participant_memberships", company().and(Expr::col("user_id").eq(subject())), "select,insert,update(version,status,joined_at,removed_at,invited_by,invitation_id,link_request_id,class_id)"),
        ("pending", "id,status,requested_role,created_at", "public.invitation_requests", member("id", "grant_place_membership", "invitation_id"), "select"),
        ("links", "id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at", "private.company_participant_link_requests", company().and(Expr::col("target_user_id").eq(subject())).and(Expr::col("requested_by").eq(uid()).or(member("id", "grant_place_membership", "link_request_id"))), "select,insert"),
    ])?;

        c.install_built(
            "takeover_write_",
            path()
                .eq("/rpc/set_takeover_exemption")
                .and(actor_check(Expr::col("admin").or(Expr::col("owner")))),
            &[
                (
                    "profiles",
                    "id",
                    "public.profiles",
                    member("id", "takeover_people", "id"),
                    "select,update(id)",
                ),
                (
                    "companies",
                    "id",
                    "public.organisations",
                    member("id", "takeover_companies", "id"),
                    "select,update(id)",
                ),
                (
                    "people",
                    "lecturer_id",
                    "private.lecturer_takeover_exemptions",
                    member("lecturer_id", "takeover_people", "id"),
                    "insert,delete,select",
                ),
                (
                    "orgs",
                    "organisation_id",
                    "private.organisation_takeover_exemptions",
                    member("organisation_id", "takeover_companies", "id"),
                    "insert,delete,select",
                ),
            ],
        )?;
        c.install_built(
            "activation_",
            path()
                .eq("/rpc/set_user_active")
                .and(actor_check(Expr::col("users").and(Expr::col("roles")))),
            &[(
                "profile",
                "id,active",
                "public.profiles",
                Expr::col("id").eq(subject()).and(Expr::col("id").ne(uid())),
                "select,update(active)",
            )],
        )
    }
}
mod write_topics {
    use super::actor_check;
    use crate::commands::{Commands, filtered_member, member, path, scalar_field, setting, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn owns_expertise() -> Expr {
        Expr::custom_keyword("CURRENT_USER")
            .eq("authenticated")
            .and(setting("request.method").eq("POST"))
            .and(path().eq("/rpc/save_own_expertise"))
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "catalogue_actor"))
                    .and_where(Expr::col("id").eq(uid()))
                    .take(),
            ))
    }

    fn deselection() -> Expr {
        Expr::col("user_id")
            .cast_as("text")
            .eq(setting("luminovia.deselect_user"))
            .and(
                Expr::col("topic_id")
                    .cast_as("text")
                    .eq(setting("luminovia.deselect_topic")),
            )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "own_expertise_",
            owns_expertise(),
            &[
                (
                    "selected",
                    "topic_id",
                    "public.lecturer_topics",
                    Expr::col("user_id").eq(uid()),
                    "select",
                ),
                (
                    "links",
                    "user_id,topic_id,verified",
                    "public.lecturer_topics",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("verified").not())
                        .and(
                            Expr::col("valid_until").is_null().or(Expr::col("topic_id")
                                .cast_as("text")
                                .eq(setting("luminovia.deselect_topic"))),
                        ),
                    "select,insert(user_id,topic_id),delete",
                ),
            ],
        )?;

        let active = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "catalogue_people"))
                .and_where(Expr::col("active"))
                .and_where(
                    Expr::col("id")
                        .cast_as("text")
                        .eq(setting("luminovia.deselect_user")),
                )
                .take(),
        );
        let staff = path()
            .is_in([
                "/rpc/course_catalogue_json_apply",
                "/rpc/set_lecturer_expertise",
            ])
            .and(actor_check(Expr::col("roles").and(Expr::col("verify"))))
            .and(active);
        let own =
            owns_expertise().and(uid().cast_as("text").eq(setting("luminovia.deselect_user")));
        let linked = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("public", "lecturer_topics"))
                .and_where(deselection())
                .take(),
        );
        c.install_built(
            "deselect_",
            staff.or(own).and(linked.not()),
            &[
                (
                    "state",
                    "user_id,topic_id,version,evidence_id",
                    "private.qualification_states",
                    deselection(),
                    "select,update(version,evidence_id)",
                ),
                (
                    "proof",
                    "id,user_id,topic_id,withdrawn_at",
                    "private.qualification_evidence",
                    deselection().and(member("id", "deselect_state", "evidence_id")),
                    "select(id,withdrawn_at),update(withdrawn_at)",
                ),
                (
                    "events",
                    "user_id,topic_id,actor_id,action,version,evidence_id",
                    "private.qualification_events",
                    deselection()
                        .and(Expr::col("actor_id").eq(uid()))
                        .and(Expr::col("action").eq("deselect"))
                        .and(member("version", "deselect_state", "version")),
                    "insert(user_id,topic_id,actor_id,action,version,evidence_id)",
                ),
            ],
        )?;
        let verify = || scalar_field("catalogue_actor", "verify");
        c.install_built(
            "catalogue_edit_",
            scalar_field("catalogue_actor", "roles"),
            &[
                (
                    "profiles",
                    "id,display_name,locale,time_zone",
                    "public.profiles",
                    Expr::col("id")
                        .eq(scalar_field("catalogue_actor", "target"))
                        .and(Expr::col("id").ne(uid()))
                        .and(actor_check(Expr::col("users").or(Expr::col("verify")))),
                    "select,update(display_name,locale,time_zone)",
                ),
                (
                    "topics",
                    "id",
                    "public.topics",
                    Expr::col("archived_at").is_null().and(verify()),
                    "select,update(id)",
                ),
                (
                    "expertise",
                    "user_id,topic_id,verified",
                    "public.lecturer_topics",
                    filtered_member("user_id", "catalogue_people", "id", Expr::col("active"))
                        .and(verify()),
                    "select,insert(user_id,topic_id),delete",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("catalogue_actor", directory::catalogue_actor()),
    built_view!("company_directory", directory::company_directory()),
    built_view!(
        "company_directory_memberships",
        directory::company_directory_memberships()
    ),
    built_view!(
        "company_directory_contacts",
        directory::company_directory_contacts()
    ),
    built_view!(
        "company_directory_notes",
        directory::company_directory_notes()
    ),
    built_view!("catalogue_people", directory::catalogue_people()),
    built_view!("catalogue_roles", directory::catalogue_roles()),
    built_view!("catalogue_topics", facts::catalogue_topics()),
    built_view!("catalogue_company", facts::catalogue_company()),
    built_view!("catalogue_visibility", facts::catalogue_visibility()),
    built_view!("catalogue_licence", facts::catalogue_licence()),
    built_view!("takeover_people", facts::takeover_people()),
    built_view!("takeover_companies", facts::takeover_companies()),
    built_view!("other_active_admin", facts::other_active_admin()),
];
fn actor_check(predicate: Expr) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .expr(predicate)
                .from(("private", "catalogue_actor"))
                .take()
                .into(),
        ),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_roles::commands(c)?;
    write_company::commands(c)?;
    write_topics::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_placement_and_own_expertise_keep_distinct_authorization() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("catalogue_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let view = |name| {
            sql.split_once(&format!("create or replace view private.{name} "))
                .unwrap()
                .1
                .split_once(';')
                .unwrap()
                .0
        };
        let placement = view("grant_place_membership");
        assert!(placement.contains(r#""id" <> "target""#));
        assert!(placement.contains(r#"SELECT "enabled" FROM "private"."reader_installation""#));
        let expertise = view("own_expertise_links");
        assert!(expertise.contains("CURRENT_USER"));
        assert!(expertise.contains("'POST'"));
        assert!(expertise.contains(r#""user_id" = (SELECT auth.uid())"#));
        assert!(expertise.contains(r#"NOT "verified""#));
        let activation = view("activation_profile");
        assert!(activation.contains(r#""id" <> (SELECT auth.uid())"#));
    }
}
