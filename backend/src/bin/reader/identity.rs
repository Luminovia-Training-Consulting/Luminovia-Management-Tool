//! Scope every projection to the service login AND the same verified Supabase
//! identity. The API never receives a TOTP secret, recovery code or factor ID.
use super::{
    Projection,
    commands::{path, uid},
};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

fn verified_totp() -> Expr {
    Expr::col(("f", "factor_type"))
        .eq("totp")
        .and(Expr::col(("f", "status")).eq("verified"))
}

pub(super) fn enrolled(user: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("auth", "mfa_factors"), "f")
            .and_where(Expr::col(("f", "user_id")).eq(user))
            .and_where(verified_totp())
            .take(),
    )
}

fn session_verified() -> Expr {
    let claim = |key: &'static str| {
        Expr::from(Func::cust("auth.jwt")).binary(PgBinOper::CastJsonField, key)
    };
    let expiry = Expr::col(("s", "not_after"));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("auth", "sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("auth", "mfa_factors"),
                "f",
                Expr::col(("f", "user_id"))
                    .equals(("s", "user_id"))
                    .and(Expr::col(("f", "id")).equals(("s", "factor_id"))),
            )
            .and_where(Expr::col(("s", "user_id")).eq(uid()))
            .and_where(Expr::col(("s", "id")).eq(claim("session_id").cast_as("uuid")))
            .and_where(Expr::col(("s", "aal")).eq("aal2"))
            .and_where(claim("aal").eq("aal2"))
            .and_where(
                expiry
                    .clone()
                    .is_null()
                    .or(expiry.gt(Func::cust("pg_catalog.statement_timestamp"))),
            )
            .and_where(verified_totp())
            .take(),
    )
}

#[derive(Clone, Copy)]
enum NativeAuth {
    Missing,
    FactorsOnly,
    SessionsAndFactors,
}

fn facts(auth: NativeAuth) -> SelectStatement {
    let enrolled = match auth {
        NativeAuth::Missing => Expr::val(false),
        _ => enrolled(uid()),
    };
    let verified = match auth {
        NativeAuth::SessionsAndFactors => session_verified(),
        _ => Expr::val(false),
    };
    Query::select()
        .expr_as(enrolled, "enrolled")
        .expr_as(verified, "verified")
        .take()
}

pub(super) fn factors(out: &mut impl Write, login: &str) -> io::Result<()> {
    let view = built_view!("reader_mfa", facts(NativeAuth::SessionsAndFactors));
    let present = |name: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_regclass").arg(name)).is_not_null()
    };
    let probe = Query::select()
        .expr_as(present("auth.mfa_factors"), "native_factors")
        .expr_as(present("auth.sessions"), "native_sessions")
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r"{probe} \gset
\if :native_factors
\if :native_sessions"
    )?;
    view.emit(out, login)?;
    writeln!(out, r"\else")?;
    view.emit_rows(
        out,
        &facts(NativeAuth::FactorsOnly).to_string(PostgresQueryBuilder),
    )?;
    writeln!(
        out,
        r"\endif
\else"
    )?;
    view.emit_rows(
        out,
        &facts(NativeAuth::Missing).to_string(PostgresQueryBuilder),
    )?;
    writeln!(out, r"\endif")
}

fn role_matches(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(predicate)
            .take(),
    )
}

fn identity() -> SelectStatement {
    let role = || Expr::col(("u", "role"));
    let confirmed = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("auth", "users"), "u")
            .and_where(Expr::col(("u", "id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .take(),
    );
    let participant = confirmed
        .and(role_matches(role().eq("participant")))
        .and(role_matches(role().ne("participant")).not());
    let pending = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "account_password_setup"), "pw")
            .and_where(Expr::col(("pw", "user_id")).equals(("p", "id")))
            .take(),
    );
    let mode = || Expr::col(("policy", "mode"));
    let admitted = mode()
        .eq("disabled")
        .or(role_matches(role().is_in(["owner", "admin"])).not())
        .or(mode()
            .eq("enrolment")
            .and(Expr::col(("f", "enrolled")).not()))
        .or(Expr::col(("f", "verified")));
    Query::select()
        .column(("p", "id"))
        .expr_as(
            role_matches(role().is_in([
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
                "client",
            ])),
            "operational",
        )
        .expr_as(participant, "participant")
        .expr_as(role_matches(role().eq("guest")), "guest")
        .from_as(("public", "profiles"), "p")
        .from_as(("private", "reader_mfa"), "f")
        .from_as(("private", "privileged_authenticator_policy"), "policy")
        .and_where(Expr::col(("p", "id")).eq(Expr::from(Query::select().expr(uid()).take())))
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("policy", "singleton")))
        .and_where(pending.not())
        .and_where(admitted)
        .take()
}

fn installation() -> SelectStatement {
    let guest = Expr::col("guest").and(path().is_in([
        "/rpc/save_profile_display_name",
        "/rpc/session_directory",
        "/rpc/account_me",
        "/rpc/save_account_profile",
        "/rpc/ui_preferences",
        "/rpc/save_ui_preferences",
    ]));
    let allowed = Query::select()
        .expr(1)
        .from(("private", "reader_identity"))
        .and_where(
            Expr::col("operational")
                .or(Expr::col("participant"))
                .or(guest),
        )
        .take();
    let terms = Expr::col(("l", "terms"));
    Query::select()
        .columns([
            ("i", "edition"),
            ("s", "enabled"),
            ("l", "starts_at"),
            ("l", "expires_at"),
            ("l", "grace_until"),
        ])
        .expr_as(
            terms
                .clone()
                .binary(PgBinOper::CastJsonField, "release_commit"),
            "licensed_release",
        )
        .expr_as(Expr::col(("a", "release_commit")), "installed_release")
        .expr_as(terms.binary(PgBinOper::GetJsonField, "modules"), "modules")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            JoinType::LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            Expr::col(("s", "singleton")).equals(("i", "singleton")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::exists(allowed))
        .take()
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_identity", identity()),
    built_view!("reader_installation", installation()),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_native_auth_never_proves_a_session() {
        for variant in [NativeAuth::Missing, NativeAuth::FactorsOnly] {
            let query = facts(variant).to_string(PostgresQueryBuilder);
            assert!(query.ends_with("FALSE AS \"verified\""));
            assert!(!query.contains("sessions"));
            assert_eq!(
                query.contains("mfa_factors"),
                matches!(variant, NativeAuth::FactorsOnly)
            );
        }
    }
}
