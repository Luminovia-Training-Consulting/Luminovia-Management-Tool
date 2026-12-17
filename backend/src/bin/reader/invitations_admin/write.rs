use crate::commands::{Commands, member, uid};
use sea_query::{Expr, ExprTrait, Query, UnionType};
use std::io::{self, Write};

fn exists(relation: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", relation))
            .take(),
    )
}

// Keep path and permission checks bound to the same actor row.
fn authorized(relation: &'static str, filter: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", relation), "a")
            .and_where(filter)
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let mut company_org = Query::select()
        .column("org")
        .from(("private", "account_invite_actor"))
        .and_where(Expr::col("manage"))
        .and_where(Expr::col("finance"))
        .take();
    let company_union = company_org
        .union(
            UnionType::All,
            Query::select()
                .column("org")
                .from(("private", "invite_company"))
                .take(),
        )
        .union(
            UnionType::All,
            Query::select()
                .column("org")
                .from(("private", "invite_academy"))
                .take(),
        )
        .take();
    c.install_built(
        "invite_lock_",
        exists("account_invite_actor").or(exists("invite_academy")),
        &[
            (
                "actor",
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
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").in_subquery(company_union)),
                "select,update(id)",
            ),
        ],
    )?;
    c.install_built(
        "invite_lock_",
        exists("invite_company"),
        &[
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("singleton").and(Expr::col("enabled")),
                "select,update(enabled)",
            ),
            (
                "class",
                "id",
                "private.course_classes",
                member("organisation_id", "invite_company", "org"),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("organisation_id")
                    .in_subquery(
                        Query::select()
                            .column("org")
                            .from(("private", "invite_company"))
                            .and_where(
                                Expr::col("path").eq("/rpc/reserve_invitation_delivery_retry"),
                            )
                            .take(),
                    )
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "dispatch",
                "invitation_id,organisation_id,status,class_id,delivery_class_bound",
                "private.company_participant_invitation_dispatches",
                Expr::tuple([Expr::col("invitation_id"), Expr::col("organisation_id")])
                    .in_subquery(
                        Query::select()
                            .columns(["source_id", "org"])
                            .from(("private", "invite_company"))
                            .and_where(
                                Expr::col("path").eq("/rpc/reserve_invitation_delivery_retry"),
                            )
                            .take(),
                    ),
                "select,update(status)",
            ),
        ],
    )?;
    c.install_built(
        "invite_",
        authorized("account_invite_actor",Expr::col(("a","manage")).and(Expr::col(("a","path")).is_in(["/rpc/reserve_account_creation","/rpc/reserve_participant_account_creation"]))),
        &[(
            "creation",
            "id,actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id,status,auth_user_id,created_at",
            "private.account_creation_requests",
            Expr::col("actor_id").eq(uid()),
            "select,insert(actor_id,request_id,email,display_name,requested_role,organisation_id,participant_organisation_id,participant_class_id),update(request_id)",
        )],
    )?;
    let company_reservation = authorized(
        "invite_company",
        Expr::col(("a", "path")).ne("/rpc/reserve_participant_account_creation"),
    );
    c.install_built(
        "invite_",
        company_reservation.clone(),
        &[(
            "dispatch",
            "id,actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound,created_at",
            "private.company_participant_invitation_dispatches",
            Expr::col("actor_id").eq(uid()),
            "select,insert(actor_id,request_id,email,display_name,organisation_id,invitation_id,status,class_id,delivery_class_bound)",
        )],
    )?;
    c.install_built(
        "invite_",
        authorized(
            "account_invite_actor",
            Expr::col(("a", "manage")).and(super::history::retry_access()),
        ),
        &[(
            "source",
            "id,email,display_name,requested_role,organisation_id,superseded_at",
            "public.invitation_requests",
            member("id", "account_invite_actor", "source_id")
                .and(Expr::col("status").eq("failed"))
                .and(Expr::col("delivery_rejected"))
                .and(Expr::col("auth_user_id").is_null())
                .and(Expr::col("requested_role").ne("owner")),
            "select,update(superseded_at)",
        )],
    )?;
    let actor_reservation =
        authorized("account_invite_actor", super::history::reservation_access());
    let reservation = Expr::col("actor_id")
        .eq(uid())
        .and(
            Expr::tuple([Expr::col("idempotency_key"), Expr::col("email")]).in_subquery(
                Query::select()
                    .columns(["request_key", "address"])
                    .from(("private", "account_invite_actor"))
                    .take(),
            ),
        )
        .and(Expr::col("requested_role").ne("owner"))
        .and(
            Expr::col("requested_role")
                .eq("participant")
                .and(member("organisation_id", "invite_company", "org"))
                .or(authorized(
                    "account_invite_actor",
                    Expr::col(("a", "manage")).and(
                        Expr::col(("invitation_requests", "organisation_id"))
                            .is_null()
                            .or(Expr::col(("a", "finance"))),
                    ),
                )),
        );
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").is_in([
            "invitation.reserved",
            "company.participant_invitation_reserved",
        ]));
    c.install_built(
        "invite_",
        actor_reservation.or(company_reservation),
        &[
            (
                "reservation",
                "id,actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of",
                "public.invitation_requests",
                reservation,
                "select,insert(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of)",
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
    c.install_built(
        "invite_academy_",
        exists("invite_academy"),
        &[
            (
                "pin",
                "installation_id",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(installation_id)",
            ),
            (
                "seat",
                "revision",
                "private.academy_seat_revision",
                Expr::col("singleton"),
                "select,update(revision)",
            ),
            (
                "course",
                "id,organisation_id",
                "public.course_runs",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("organisation_id").in_subquery(
                        Query::select()
                            .column("org")
                            .from(("private", "invite_academy"))
                            .and_where(Expr::col("source_id").is_not_null())
                            .take(),
                    )),
                "select,update(id)",
            ),
            (
                "requests",
                "id,actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,status,created_at,user_id,delivery_course_bound,delivery_course_id,retry_of,delivery_rejected",
                "private.academy_account_requests",
                Expr::tuple([Expr::col("actor_id"), Expr::col("request_id")]).in_subquery(
                    Query::select()
                        .columns(["id", "request_key"])
                        .from(("private", "invite_academy"))
                        .take(),
                )
                .or(member("id", "invite_academy", "source_id"))
                .or(member("retry_of", "invite_academy", "source_id")),
                "select,update(request_id),insert(actor_id,request_id,installation_id,email,display_name,role,organisation_id,mode,company_invitation,delivery_course_bound,delivery_course_id,retry_of)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_writes_preserve_request_pins_and_role_scope() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("invitation_writer"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for path in [
            "/rpc/reserve_account_creation",
            "/rpc/reserve_participant_account_creation",
            "/rpc/reserve_account_invitation",
            "/rpc/reserve_invitation_delivery_retry",
        ] {
            assert!(sql.contains(path));
        }
        assert!(sql.contains("company_participant_invitation_dispatches"));
        assert!(sql.contains("idempotency_key"));
        assert!(sql.contains("retry_of"));
        assert!(sql.contains("requested_role"));
        assert!(sql.contains("grant select,insert(actor_id,idempotency_key,email,display_name,requested_role,organisation_id,retry_of) on private.invite_reservation to authenticated;"));
        assert!(sql.contains("grant select,update(superseded_at)"));
    }
}
