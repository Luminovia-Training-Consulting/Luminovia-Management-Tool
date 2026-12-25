//! Preflight checks for trigger installation and its versioned seals.
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

use crate::trigger_catalogue::signature_hash;

pub(super) fn role_check(login: &str, check: Expr) -> String {
    // The empty regrole cast aborts the installer transaction on false or NULL.
    let role: Expr = Expr::case(check, login.to_owned()).finally("").into();
    Query::select()
        .expr(role.cast_as("regrole"))
        .to_string(PostgresQueryBuilder)
}

pub(super) fn function(login: &str, signature: &str, hash: &str) -> String {
    let source = Func::cust("pg_catalog.pg_get_functiondef")
        .arg(Expr::val(format!("private.{signature}")).cast_as("regprocedure"));
    role_check(login, signature_hash(source.into()).eq(hash))
}

fn definition(alias: &'static str) -> Expr {
    Func::cust("pg_catalog.pg_get_triggerdef")
        .arg(Expr::col((alias, "oid")))
        .into()
}
/// Compare the installed trigger to its original definition or to a
/// PostgreSQL-normalized probe on the same table, with only its name changed.
pub(super) fn verified_probe<const N: usize>(
    table: &str,
    name: &str,
    routine: &str,
    original: &str,
    probes: [&'static str; N],
) -> SelectStatement {
    use sea_query::JoinType::InnerJoin;
    let probe_name = Expr::val("CREATE TRIGGER ")
        .concatenate(Expr::col(("probe", "tgname")).cast_as("text"))
        .concatenate(" ");
    let normalized = Func::cust("pg_catalog.replace")
        .arg(definition("probe"))
        .arg(probe_name)
        .arg(format!("CREATE TRIGGER {name} "));
    let accepted = definition("t")
        .eq(original.to_owned())
        .or(definition("t").eq(normalized));
    let expected = Func::cust("pg_catalog.to_regprocedure").arg(format!("private.{routine}()"));
    Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            InnerJoin,
            ("pg_catalog", "pg_trigger"),
            "probe",
            Expr::col(("probe", "tgrelid"))
                .equals(("t", "tgrelid"))
                .and(Expr::col(("probe", "tgname")).is_in(probes)),
        )
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(table.to_owned()).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(name.to_owned()))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(Expr::col(("t", "tgfoid")).eq(expected))
        .and_where(accepted)
        .take()
}

pub(super) fn trigger_definition() -> Expr {
    definition("t")
}

fn trigger_comment() -> Expr {
    Func::cust("pg_catalog.obj_description")
        .arg(Expr::col(("t", "oid")))
        .arg("pg_trigger")
        .into()
}

/// Only compile-time installer descriptors may supply table and event names.
pub(super) struct Trigger<'a> {
    pub table: &'a str,
    pub name: &'a str,
    pub event: &'a str,
    pub function: &'a str,
    pub guard: Guard<'a>,
}
pub(super) enum Guard<'a> {
    Participant {
        digest: &'a str,
        args: &'a str,
        marker: &'a str,
    },
    Activity {
        digest: &'static str,
        key: &'static str,
        filter: &'static str,
    },
    // All claim functions are pinned together before any trigger is replaced.
    Claim {
        financial: bool,
    },
    Commission {
        digest: &'static str,
    },
    Effect {
        digest: &'static str,
        legacy: Option<(&'static str, &'static str)>,
    },
}
impl Trigger<'_> {
    fn seal(&self, login: &str) -> Expr {
        let (label, version, owner) = match self.guard {
            Guard::Activity { .. } => ("business activity", 1, login),
            Guard::Commission { .. } => (self.name, 1, login),
            Guard::Participant { marker, .. } => (self.name, 1, marker),
            _ => (self.name, 2, login),
        };
        Expr::val(format!("Luminovia Rust {label} {owner} v{version} "))
            .concatenate(signature_hash(trigger_definition()))
    }
    fn row(&self) -> SelectStatement {
        Query::select()
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(self.table).cast_as("regclass")))
            .and_where(Expr::col(("t", "tgname")).eq(self.name))
            .take()
    }
    pub(super) fn verify(&self, login: &str, original_when: &str) -> String {
        let shape = format!(
            "CREATE TRIGGER {} {} ON {} FOR EACH ROW",
            self.name, self.event, self.table
        );
        let args = match self.guard {
            Guard::Participant { args, .. } => args.to_owned(),
            Guard::Activity { key, filter, .. } => format!("'{key}', '{filter}'"),
            _ => String::new(),
        };
        let call = format!("EXECUTE FUNCTION private.{}({args})", self.function);
        let mut accepted = trigger_definition().eq(format!("{shape}{original_when} {call}"));
        let (digest, legacy) = match self.guard {
            Guard::Participant { digest, .. } => (Some(digest), None),
            Guard::Claim { financial } => {
                (None, financial.then_some(("claim_ledger", "allocation")))
            }
            Guard::Commission { digest } | Guard::Activity { digest, .. } => (Some(digest), None),
            Guard::Effect { digest, legacy } => (Some(digest), legacy),
        };
        if let Some((flag, marker)) = legacy {
            // Reference text only, matching the old PostgreSQL deparser exactly.
            let prior = format!(
                "{shape} WHEN (((SESSION_USER <> '{login}'::name) OR (current_setting('luminovia.{flag}'::text, true) IS DISTINCT FROM 'rust-v1'::text))) {call}"
            );
            accepted = accepted.or(trigger_comment()
                .eq(format!("Luminovia Rust {marker} v1"))
                .and(trigger_definition().eq(prior)));
        }
        let has_shape: Expr = Func::cust("pg_catalog.starts_with")
            .arg(trigger_definition())
            .arg(format!("{shape} WHEN "))
            .into();
        accepted = accepted.or(has_shape.and(trigger_comment().eq(self.seal(login))));
        let mut check = self.row();
        check
            .expr(Expr::val(1))
            .and_where(Expr::col(("t", "tgisinternal")).not())
            .and_where(Expr::col(("t", "tgenabled")).eq("O"))
            .and_where(
                Expr::col(("t", "tgfoid"))
                    .eq(Expr::val(format!("private.{}()", self.function)).cast_as("regprocedure")),
            );
        if let Some(hash) = digest {
            let body = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
            check.and_where(signature_hash(body.into()).eq(hash));
        }
        role_check(login, Expr::exists(check.and_where(accepted).take()))
    }
    pub(super) fn comment(&self, login: &str) -> String {
        self.row()
            .expr(
                Func::cust("pg_catalog.format")
                    .arg(format!("comment on trigger %I on {} is %L", self.table))
                    .arg(self.name)
                    .arg(self.seal(login)),
            )
            .to_string(PostgresQueryBuilder)
    }
}
#[cfg(test)]
mod tests {
    use super::{Guard, Trigger, function};
    fn claim(financial: bool) -> Trigger<'static> {
        Trigger {
            table: "public.job_claims",
            name: "claim_guard",
            event: "BEFORE INSERT",
            function: "check_claim_capacity",
            guard: Guard::Claim { financial },
        }
    }
    #[test]
    fn preflights_fail_closed_and_legacy_seals_are_opt_in() {
        let login = "claim_fixture";
        let hash = "a".repeat(64);
        let check = function(login, "check_claim_capacity()", &hash);
        for term in [
            "pg_catalog.pg_get_functiondef",
            "pg_catalog.sha256",
            "regprocedure",
            &hash,
            "ELSE ''",
            "regrole",
        ] {
            assert!(check.contains(term), "{check}");
        }
        let plain = claim(false).verify(login, "");
        let legacy = claim(true).verify(login, "");
        assert!(legacy.contains("rust-v1") && legacy.contains("Luminovia Rust allocation v1"));
        assert!(!plain.contains("rust-v1"));
        for sql in [plain, legacy] {
            for term in [
                "tgfoid",
                "tgisinternal",
                "tgenabled",
                "public.job_claims",
                "pg_catalog.starts_with",
                "Luminovia Rust claim_guard claim_fixture v2 ",
                "ELSE ''",
                "regrole",
            ] {
                assert!(sql.contains(term), "{sql}");
            }
            assert!(!sql.ends_with(';'));
        }
    }

    #[test]
    fn comment_renders_a_quoted_identifier_and_a_shared_seal() {
        let sql = claim(false).comment("claim_fixture");
        assert!(sql.contains("comment on trigger %I on public.job_claims is %L"));
        assert!(sql.contains("Luminovia Rust claim_guard claim_fixture v2 "));
        assert!(sql.contains("pg_catalog.pg_get_triggerdef"));
        assert!(!sql.contains("\\gexec"));
    }
}
