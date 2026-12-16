//! Direct catalogue edges in a local replay. Object IDs are only keys within
//! this snapshot. No object identifiers or row contents are exported as OIDs.
#[path = "catalogue_common/connection_dao.rs"]
mod connection_dao;
#[path = "catalogue_dependencies/dao.rs"]
mod dao;
#[path = "catalogue_common/format.rs"]
mod format;
#[path = "catalogue_dependencies/identity_dao.rs"]
mod identity_dao;
#[path = "catalogue_dependencies/report.rs"]
mod report;
#[path = "catalogue_common/sort.rs"]
mod sort;
#[path = "catalogue_dependencies/sources.rs"]
mod sources;
#[path = "catalogue_dependencies/sources_dao.rs"]
mod sources_dao;

use serde_json::{Value, json};
use sqlx::Connection;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[path = "catalogue_common/scope.rs"]
mod scope;
use scope::{BOUNDARY, SCHEMAS, in_scope};

type Address = (i64, i64, i32);

struct Dependency {
    source: Address,
    target: Address,
    kind: String,
}

struct Edge {
    origin: &'static str,
    dependency: Dependency,
}

#[derive(Default)]
struct Graph {
    addresses: BTreeSet<Address>,
    edges: Vec<Edge>,
}

impl Graph {
    fn include(
        &mut self,
        sources: &sources::Sources,
        classes: &BTreeMap<i64, String>,
        relation: i64,
        mut dep: Dependency,
    ) -> Result<()> {
        let (class, oid, sub) = dep.source;
        let (reference, object, column) = dep.target;
        let Some(name) = classes.get(&class) else {
            return Ok(());
        };
        let target = classes.get(&reference).map_or("", String::as_str);
        let Some((origin, resolved, id, subid)) =
            sources.resolve(name, oid, sub, (target, object, column))
        else {
            return Ok(());
        };
        let class = if resolved == "pg_class" {
            relation
        } else if resolved == name {
            class
        } else {
            return Err("unexpected catalogue remapping".into());
        };
        dep.source = (class, id, subid);
        self.addresses.extend([dep.source, dep.target]);
        self.edges.push(Edge {
            origin,
            dependency: dep,
        });
        Ok(())
    }
    fn finish(self, objects: BTreeMap<Address, Value>) -> Result<Value> {
        let mut edges = Vec::with_capacity(self.edges.len());
        for Edge {
            origin,
            dependency: dep,
        } in self.edges
        {
            let source = objects
                .get(&dep.source)
                .ok_or("unresolved dependency source")?;
            let referenced = objects
                .get(&dep.target)
                .ok_or("unresolved dependency target")?;
            edges.push(
                json!({"origin":origin,"source":source,"referenced":referenced,"deptype":dep.kind}),
            );
        }
        Ok(report::report(edges))
    }
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 2 || !Path::new(&args[0]).is_absolute() || args[1].is_empty() {
        return Err("usage: catalogue_dependencies /absolute/socket/directory database".into());
    }
    let mut conn =
        connection_dao::open(Path::new(&args[0]), &args[1], "luminovia-dependencies").await?;
    let mut tx = conn.begin().await?;
    let sources = sources_dao::load(&mut tx).await?;
    let graph = dao::scan(&mut tx, &sources).await?;
    let objects = identity_dao::identify(&mut tx, &graph.addresses).await?;
    tx.rollback().await?;
    let report = graph.finish(objects)?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    format::write(&mut out, &report, 0)?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

#[test]
fn normalize_view_reference_and_require_both_object_identities() {
    let mut sources = sources::Sources::default();
    sources.relation(17, "public", "my_view", "v");
    sources.rule(20, 17, "_RETURN");
    let classes = BTreeMap::from([(1, "pg_class".into()), (2, "pg_rewrite".into())]);
    let mut graph = Graph::default();
    for target in [(1, 17, 0), (1, 17, 2), (99, 111, 0)] {
        graph
            .include(
                &sources,
                &classes,
                1,
                Dependency {
                    source: (2, 20, 0),
                    target,
                    kind: "n".into(),
                },
            )
            .unwrap();
    }
    assert_eq!(graph.edges.len(), 2);
    assert_eq!(
        graph.addresses,
        BTreeSet::from([(1, 17, 0), (1, 17, 2), (99, 111, 0)])
    );
    assert!(graph.finish(BTreeMap::new()).is_err());
}
