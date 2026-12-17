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
