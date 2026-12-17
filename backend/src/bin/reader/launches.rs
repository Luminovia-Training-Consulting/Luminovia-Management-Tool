//! Bind every transient grant to a live Supabase session. Restrict lookups
//! to the hashed proof triplet and never project signing or verification keys.
use super::{Projection, commands::Commands};
use crate::commands::{optional_setting, path, setting_uuid};
use sea_query::{Expr, ExprTrait, Func};

#[path = "launches/read.rs"]
mod read;
#[path = "launches/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("launch_match", read::matching()),
    built_view!("launch_scope", read::scope()),
    built_view!("launch_registration", read::registration()),
    built_view!("launch_columns", read::columns()),
];

const BEGIN: &str = "/rpc/lti_begin_dynamic_registration";
const CONSUME: &str = "/rpc/consume_lti_launch";

fn preparing(route: Expr) -> Expr {
    route.is_in(["/rpc/prepare_lti_launch", "/rpc/prepare_lti_placement"])
}

fn now() -> Expr {
    Func::cust("pg_catalog.clock_timestamp").into()
}

fn proofs(col: impl Fn(&'static str) -> Expr) -> Expr {
    let digest = |pin| {
        Func::cust("pg_catalog.decode")
            .arg(optional_setting(pin))
            .arg("hex")
    };
    col("hint_hash")
        .eq(digest("luminovia.launch_hint"))
        .and(col("message_hash").eq(digest("luminovia.launch_message")))
        .and(col("browser_hash").eq(digest("luminovia.launch_browser")))
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
