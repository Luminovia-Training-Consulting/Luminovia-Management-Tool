//! Keep the original trigger for every other caller, including nested writes.
use luminovia_backend::invoice_repository::activity_fingerprint;
use std::borrow::Cow;
use std::io::{self, Write};

pub(super) fn fingerprint(queries: &[&str]) -> String {
    rolling_fingerprint(queries, &[])
}

pub(super) fn rolling_fingerprint(queries: &[&str], prior: &[&'static str]) -> String {
    command_gate(current(queries).chain(historical(prior)))
}

// Trigger definitions are compared byte for byte on upgrades. Older workers
// installed the historical pins first, unlike the participant commands.
pub(super) fn worker_fingerprint(prior: &[&'static str], queries: &[&str]) -> String {
    command_gate(historical(prior).chain(current(queries)))
}

pub(super) fn signed_worker(prior: &[&'static str], queries: &[&str]) -> sea_query::Expr {
    use sea_query::{ExprTrait, Func};
    assert!(!prior.is_empty() || !queries.is_empty());
    let pins = historical(prior)
        .chain(current(queries))
        .map(Cow::into_owned);
    crate::trigger_catalogue::signature_hash(Func::cust("pg_catalog.current_query").into())
        .is_in(pins)
}

pub(super) fn worker_session(login: &str, service: bool) -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait};
    if service {
        return crate::worker_login::worker_session(login);
    }
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
}

fn current<'a>(queries: &'a [&'a str]) -> impl Iterator<Item = Cow<'static, str>> + 'a {
    queries.iter().map(|q| Cow::Owned(activity_fingerprint(q)))
}

fn historical<'a>(prior: &'a [&'static str]) -> impl Iterator<Item = Cow<'static, str>> + 'a {
    prior.iter().map(|hash| {
        assert!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid legacy command digest"
        );
        Cow::Borrowed(*hash)
    })
}

fn command_gate(digests: impl Iterator<Item = Cow<'static, str>>) -> String {
    const PREFIX: &str = "encode(sha256(convert_to(current_query(),'UTF8')),'hex') in (";
    let mut gate = String::with_capacity(PREFIX.len() + digests.size_hint().0 * 67);
    gate.push_str(PREFIX);
    for (index, digest) in digests.enumerate() {
        if index != 0 {
            gate.push(',');
        }
        gate.push('\'');
        gate.push_str(&digest);
        gate.push('\'');
    }
    gate.push(')');
    gate
}

pub(super) struct Trigger<'a> {
    pub table: &'a str,
    pub event: &'a str,
    pub name: &'a str,
    pub function: &'a str,
    pub args: &'a str,
    pub digest: &'a str,
    pub original: &'a str,
}

impl Trigger<'_> {
    pub(super) fn install(
        &self,
        out: &mut impl Write,
        login: &str,
        eligible: &str,
    ) -> io::Result<()> {
        self.emit(
            out,
            login,
            login,
            &format!("session_user='{login}'::name and ({eligible})"),
        )
    }
    pub(super) fn paired(
        &self,
        out: &mut impl Write,
        login: &str,
        eligible: &str,
    ) -> io::Result<()> {
        self.emit(out, login, "paired", eligible)
    }
    fn emit(
        &self,
        out: &mut impl Write,
        login: &str,
        marker: &str,
        eligible: &str,
    ) -> io::Result<()> {
        let Self {
            table,
            event,
            name,
            function,
            args,
            digest,
            original,
        } = self;
        let retained = if original.is_empty() {
            String::new()
        } else {
            format!("({original}) and ")
        };
        let previous = if original.is_empty() {
            String::new()
        } else {
            format!(" WHEN ({original})")
        };
        let trigger = crate::trigger_verification::Trigger {
            table,
            event,
            name,
            function,
            guard: crate::trigger_verification::Guard::Participant {
                digest,
                args,
                marker,
            },
        };
        let verification = trigger.verify(login, &previous);
        let comment = trigger.comment(login);
        writeln!(
            out,
            r#"{verification};
create or replace trigger {name} {event} on {table} for each row
 when ({retained}(pg_trigger_depth()=0 and ({eligible})) is not true)
 EXECUTE FUNCTION private.{function}({args});
{comment}
 \gexec"#
        )
    }
}
