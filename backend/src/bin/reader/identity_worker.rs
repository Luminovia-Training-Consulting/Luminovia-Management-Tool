//! Optional offline provisioning. Invoke in a migration transaction only after
//! deploying the accounts worker. Never use a PostgREST or portal login.
use std::io::{self, Write};

use crate::commands::{setting, setting_uuid};
use crate::worker_login;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
#[path = "identity_worker/views.rs"]
mod views;

/// This projection is also compared to the installed mode via pg_get_viewdef.
/// Keep the column order and the one-argument isolation setting stable.
pub(super) fn scope(login: &str, provision_profiles: bool) -> String {
    let op = setting("luminovia.identity_op");
    let edition = Expr::col(("i", "edition"));
    let mut query = Query::select()
        .columns([("i", "installation_id"), ("i", "edition")])
        .expr_as(op.clone(), "op")
        .take();
    for (field, key) in [
        ("request_id", "luminovia.identity_request"),
        ("invitation", "luminovia.identity_invite"),
        ("actor", "luminovia.identity_actor"),
        ("target", "luminovia.identity_user"),
        ("org", "luminovia.identity_org"),
        ("course", "luminovia.identity_course"),
    ] {
        query.expr_as(setting_uuid(key), field);
    }
    query
        .expr_as(setting("luminovia.identity_mail"), "mail")
        .expr_as(provision_profiles, "provision_profiles")
        .from_as(("private", "installation_identity"), "i")
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::custom_keyword("SESSION_USER").eq(Expr::val(login).cast_as("name")))
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(
            Func::cust("pg_catalog.current_setting")
                .arg("transaction_isolation")
                .eq("serializable"),
        )
        .and_where(
            Expr::col(("i", "installation_id")).eq(setting_uuid("luminovia.identity_installation")),
        )
        .and_where(
            edition
                .clone()
                .eq("internal")
                .and(
                    op.clone()
                        .is_in(["creation", "invitation", "claim", "dispatch"]),
                )
                .or(edition
                    .ne("internal")
                    .and(op.is_in(["academy", "reject", "reserve"]))),
        )
        .to_string(PostgresQueryBuilder)
}

fn placement(table: &str, trigger: &str, function: &str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_trigger"))
            .and_where(Expr::col("tgrelid").eq(Expr::val(table).cast_as("regclass")))
            .and_where(Expr::col("tgname").eq(trigger))
            .and_where(Expr::col("tgfoid").eq(Expr::val(function).cast_as("regprocedure")))
            .and_where(Expr::col("tgenabled").eq("O"))
            .take(),
    )
}

pub(crate) fn service_views(
    out: &mut impl Write,
    login: &str,
    provision_profiles: bool,
) -> io::Result<()> {
    worker_login::validate_login(login)
        .map_err(|e| io::Error::new(e.kind(), "invalid identity worker login"))?;
    if !provision_profiles {
        super::profile_handoff::require_signup(out)?;
    }
    let scope = scope(login, provision_profiles);
    let role = crate::trigger_verification::role_check(
        login,
        Expr::exists(worker_login::standalone(login)),
    );
    let triggers = crate::trigger_verification::role_check(
        login,
        placement(
            "private.account_creation_requests",
            "account_creation_participant_placement",
            "private.finalise_participant_placement()",
        )
        .and(placement(
            "private.company_participant_memberships",
            "company_participant_class_origin",
            "private.resolve_invited_participant_class()",
        )),
    );
    writeln!(
        out,
        r#"{role};
{triggers};
 grant usage on schema private to "{login}";
 create or replace view private.identity_scope with (security_barrier=true) as {scope};
 revoke all on private.identity_scope from public,anon,authenticated,service_role;
 grant select on private.identity_scope to "{login}";"#
    )?;
    views::install(out, login)?;
    super::role_admission::identity(out, login)?;
    super::password_facts::install(out, login)?;
    // Preserve all legacy paths. The dedicated login owns the two placement
    // transitions in Rust only when the exact tenant and target are bound.
    writeln!(
        out,
        r#"create or replace trigger account_creation_participant_placement after update of status on private.account_creation_requests for each row
 when (old.status='reserved' and new.status='created' and new.participant_organisation_id is not null and
 not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='creation'
 and new.id::text=current_setting('luminovia.identity_request',true) and new.auth_user_id::text=current_setting('luminovia.identity_user',true)
 and new.participant_organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.finalise_participant_placement();
 create or replace trigger company_participant_class_origin before insert or update of status,invitation_id on private.company_participant_memberships for each row
 when (not coalesce(session_user='{login}'::name and current_user=session_user and current_setting('luminovia.identity_op',true)='invitation'
 and new.status='pending' and new.invitation_id::text=current_setting('luminovia.identity_invite',true)
 and new.user_id::text=current_setting('luminovia.identity_user',true) and new.organisation_id::text=current_setting('luminovia.identity_org',true),false))
 execute function private.resolve_invited_participant_class();"#
    )
}
