//! Only the reserved target's setup facts are visible to the identity worker.
//! No secrets, hashes, arbitrary metadata or operations on another account.
//! Leave GoTrue's synchronous security hook fully enabled on all paths.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

#[path = "password_facts/live.rs"]
mod live;
#[path = "password_facts/policy.rs"]
mod policy;

fn provider_columns() -> SelectStatement {
    let present = |name| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("pg_catalog", "pg_attribute"))
                .and_where(Expr::col("attrelid").eq(Expr::val("auth.users").cast_as("regclass")))
                .and_where(Expr::col("attname").eq(name))
                .and_where(Expr::col("attnum").gt(0))
                .and_where(Expr::col("attisdropped").not())
                .take(),
        )
    };
    Query::select()
        .expr_as(
            present("invited_at")
                .and(present("encrypted_password"))
                .and(present("raw_app_meta_data")),
            "native_password_facts",
        )
        .take()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let check =
        crate::trigger_verification::role_check(login, crate::profile_handoff::password_hook());
    let columns = provider_columns().to_string(PostgresQueryBuilder);
    let live = live::statement().to_string(PostgresQueryBuilder);
    let fallback = policy::fallback().to_string(PostgresQueryBuilder);
    let gate = policy::gate().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"{check};
{columns} \gset
\if :native_password_facts
create or replace view private.identity_password_facts with (security_barrier=true) as {live};
\else
-- Minimal installations without the provider columns cannot establish a
-- password transition. Other worker operations remain available.
create or replace view private.identity_password_facts with (security_barrier=true) as {fallback};
\endif
create or replace view private.identity_password_gate with (security_barrier=true) as {gate}
 with local check option;
revoke all on private.identity_password_facts,private.identity_password_gate from public,anon,authenticated,service_role;
grant select on private.identity_password_facts to "{login}";
grant select(user_id),insert(user_id) on private.identity_password_gate to "{login}";"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_check_requires_every_live_column_on_auth_users() {
        let sql = provider_columns().to_string(PostgresQueryBuilder);
        for term in [
            "invited_at",
            "encrypted_password",
            "raw_app_meta_data",
            "native_password_facts",
        ] {
            assert!(sql.contains(term), "{sql}");
        }
        for term in ["EXISTS", "auth.users", "attnum", "attisdropped"] {
            assert_eq!(sql.matches(term).count(), 3, "{sql}");
        }
    }
}
