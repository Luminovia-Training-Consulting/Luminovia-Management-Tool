//! Schema inventory for local replays. Only the PostgreSQL catalogue is read.
//! Keep JSON ordering compatible with the hashes in the migration ledger.
#[path = "catalogue_inventory/aggregates_dao.rs"]
mod aggregates_dao;
#[path = "catalogue_common/connection_dao.rs"]
mod connection_dao;
#[path = "catalogue_common/format.rs"]
mod format;
#[path = "catalogue_inventory/grants_dao.rs"]
mod grants_dao;
#[path = "catalogue_inventory/policy_dao.rs"]
mod policy_dao;
#[path = "catalogue_inventory/relations_dao.rs"]
mod relations_dao;
#[path = "catalogue_inventory/routines_dao.rs"]
mod routines_dao;
#[path = "catalogue_common/sort.rs"]
mod sort;
#[path = "catalogue_inventory/structure_dao.rs"]
mod structure_dao;
use serde_json::{Value, json};
use sqlx::Connection;
use std::io::Write;
use std::path::Path;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "catalogue_common/scope.rs"]
mod scope;
use scope::{BOUNDARY, SCHEMAS, in_scope};
const LIMITS: [&str; 5] = [
    "Schema membership is a discovery boundary. Owner and extension fields describe catalogue ownership.",
    "Managed-schema coverage is limited to the named boundary relations, project-routine triggers and portal-prefixed Storage policies.",
    "Grant entries show object ACLs with built-in defaults and future-object default ACL records. Missing column ACL rows mean no stored column ACL.",
    "Role inheritance, runtime-generated Supabase grants, actual actor visibility and current external consumers require separate evidence.",
    "Routine identity uses schema, name and identity arguments. Aggregate implementations, scheduler state and dynamic SQL dependencies require separate inventory.",
];
fn entry(kind: &str, schema: &str, name: &str, detail: &str, data: Value) -> Value {
    let mut row = json!({"kind":kind,"schema":schema,"name":name,"detail":detail});
    row["data"] = data;
    row
}
fn sorted(mut rows: Vec<Value>, grants: bool) -> Value {
    // Only serialize the payload for equal object keys, such as a future
    // grant. The common path compares just the four UTF-8 fields.
    rows.sort_unstable_by(|a, b| {
        for key in ["kind", "schema", "name", "detail"] {
            let cmp = a[key].as_str().cmp(&b[key].as_str());
            if !cmp.is_eq() {
                return cmp;
            }
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        sort::append_jsonb_text(&mut left, &a["data"]);
        sort::append_jsonb_text(&mut right, &b["data"]);
        left.cmp(&right)
    });
    if grants {
        for row in &mut rows {
            if row["schema"] == "" {
                row["schema"] = Value::Null;
            }
        }
    }
    Value::Array(rows)
}
async fn inventory(socket: &Path, database: &str) -> Result<Value> {
    let mut conn = connection_dao::open(socket, database, "luminovia-inventory").await?;
    let mut tx = conn.begin().await?;
    let (mut objects, extensions) = relations_dao::load(&mut tx).await?;
    objects.extend(routines_dao::load(&mut tx, &extensions).await?);
    objects.extend(policy_dao::load(&mut tx).await?);
    objects.extend(structure_dao::load(&mut tx).await?);
    let grants = grants_dao::load(&mut tx).await?;
    tx.rollback().await?;
    let mut report = json!({"format_version":1,"scope":{"application_schemas":SCHEMAS,"boundary_relations":BOUNDARY,
        "extensions":"Installed extension headers and membership for inventoried relations and routines.","limits":LIMITS}});
    report["objects"] = sorted(objects, false);
    report["grants"] = sorted(grants, true);
    Ok(report)
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 || !Path::new(&args[0]).is_absolute() || args[1].is_empty() {
        return Err("usage: catalogue_inventory /absolute/socket/directory database".into());
    }
    let report = inventory(Path::new(&args[0]), &args[1]).await?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    format::write(&mut out, &report, 0)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_scope_is_exact() {
        assert!(in_scope("public", "any", "p"));
        assert!(in_scope("storage", "objects", "r"));
        assert!(!in_scope("storage", "objects_extra", "r"));
        assert!(!in_scope("private", "idx", "i"));
    }
    #[test]
    fn global_defaults_sort_before_namespaced_grants() {
        let make = |schema: &str| entry("future_default", schema, "owner", "r", json!({}));
        let rows = sorted(vec![make("public"), make(""), make("private")], true);
        assert!(rows[0]["schema"].is_null());
        assert_eq!(rows[1]["schema"], "private");
        assert_eq!(rows[2]["schema"], "public");
    }
}
