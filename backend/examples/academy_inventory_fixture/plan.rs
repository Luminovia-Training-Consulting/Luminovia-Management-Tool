//! Historical Compose snapshots only. No database connection, credentials,
//! or mutable statements. The native operator uses parameterized SQLx reads.
use super::contract::{Terms, validate_terms};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    terms: Terms,
    exact: bool,
    operational: bool,
}

mod capacity_dao;
mod ledger_dao;
mod licence_dao;

pub(crate) fn build() -> Option<Value> {
    let mut input = Vec::new();
    std::io::stdin().take(16385).read_to_end(&mut input).ok()?;
    if input.len() > 16384 {
        return None;
    }
    render(serde_json::from_slice(&input).ok()?)
}

fn render(request: Request) -> Option<Value> {
    let Request {
        terms,
        exact,
        operational,
    } = request;
    validate_terms(&terms).ok()?;
    let wire = exact
        .then(|| serde_json::to_string(&terms))
        .transpose()
        .ok()?;
    let licence = licence_dao::licence(
        &terms.installation_id,
        &terms.edition,
        &terms.release_commit,
        wire.as_deref(),
    );
    let mut prefix = Vec::new();
    luminovia_backend::transaction_dao::ScriptProfile::Evidence
        .begin(&mut prefix)
        .ok()?;
    let prefix = String::from_utf8(prefix).ok()?;
    let present = ledger_dao::present();
    let ledger = ledger_dao::entries(operational);
    let quota = if operational {
        capacity_dao::capacity(&terms.installation_id)
    } else {
        String::new()
    };
    // Only the psql control flow is fixed here. A version-only ledger may
    // lack the statements column, so the two projections must be distinct.
    let sql = format!(
        r"{prefix}{licence};
\if :ROW_COUNT
{present} \gset
\if :academy_has_ledger
\echo ledger
{ledger};
\echo ledger-end
\else
\echo absent
\endif
{quota}
\echo inventory-end
\endif
commit;
"
    );
    Some(json!({"sql":sql,"licenceQuery":licence}))
}
