//! Only expose hashes of primary keys directly referencing Auth. Empty
//! foreign keys still produce markers, missing constraints block removal.
use std::io::{self, Write};

#[path = "removal_account/references.rs"]
mod references;
#[path = "removal_account/roots.rs"]
mod roots;

pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    roots::install(out, reviewer, worker)?;
    let references = references::statement(reviewer, worker);
    writeln!(
        out,
        r#"
{references}
\gexec
revoke all on private.removal_account_references from public,anon,authenticated,service_role;
grant select on private.removal_account_references to "{reviewer}","{worker}";
"#
    )
}
