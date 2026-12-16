//! Exercise the real bootstrap files against a private, disposable Unix socket.
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
};

struct Cluster(tempfile::TempDir);
impl Cluster {
    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(name);
        for (key, _) in std::env::vars_os() {
            if key.as_encoded_bytes().starts_with(b"PG") {
                cmd.env_remove(key);
            }
        }
        cmd.env("PGHOST", self.0.path())
            .env("PGDATA", self.0.path().join("data"))
            .env("PGUSER", "postgres")
            .env("POSTGRES_USER", "postgres")
            .env("PGDATABASE", "postgres");
        cmd
    }
    fn init(&self, name: &str) {
        let db = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap()
            .join("deploy/hostinger/supabase/upstream/volumes/db");
        success(
            self.command("psql")
                .args(["-X", "-w", "-v", "ON_ERROR_STOP=1", "-f"])
                .arg(db.join(name)),
        );
    }
    fn inventory(&self) -> Value {
        let output = success(
            self.command(env!("CARGO_BIN_EXE_migration-history"))
                .arg("optional-service-inventory"),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}
impl Drop for Cluster {
    fn drop(&mut self) {
        let _ = self
            .command("pg_ctl")
            .args(["-m", "fast", "-w", "stop"])
            .output();
    }
}

fn success(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
#[ignore = "requires local PostgreSQL tools and a non-root user"]
fn optional_bootstrap_inventory_distinguishes_databases_and_missing_targets() {
    let cluster = Cluster(tempfile::tempdir_in("/tmp").unwrap());
    success(cluster.command("initdb").args([
        "-U",
        "postgres",
        "-A",
        "trust",
        "--no-locale",
        "-E",
        "UTF8",
    ]));
    success(
        cluster
            .command("pg_ctl")
            .arg("-l")
            .arg(cluster.0.path().join("postgres.log"))
            .arg("-o")
            .arg(format!("-h '' -k {}", cluster.0.path().display()))
            .args(["-w", "start"]),
    );
    let missing = cluster
        .command(env!("CARGO_BIN_EXE_migration-history"))
        .arg("optional-service-inventory")
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    cluster.init("_supabase.sql");
    cluster.init("realtime.sql");
    let clean = cluster.inventory();
    assert_eq!(clean["retirement_authorized"], false);
    assert_eq!(clean["external_callers_verified"], false);
    for database in ["postgres", "_supabase"] {
        let checks = clean["databases"][database].as_object().unwrap();
        assert_eq!(checks.len(), 7);
        assert!(checks.values().all(|v| v == false), "{checks:?}");
    }
    cluster.init("logs.sql");
    let logs = cluster.inventory();
    assert_eq!(logs["databases"]["_supabase"]["analytics_schema"], true);
    assert_eq!(logs["databases"]["_supabase"]["supavisor_schema"], false);
    cluster.init("pooler.sql");
    let both = cluster.inventory();
    assert_eq!(both["databases"]["_supabase"]["supavisor_schema"], true);
    assert_eq!(
        both["databases"]["postgres"],
        clean["databases"]["postgres"]
    );
    assert_eq!(both, cluster.inventory());

    // PostgreSQL alone does not ship pg_net. Install the original schema and
    // trigger function definition without invoking it or enabling networking.
    let source =
        include_str!("../../../../deploy/hostinger/supabase/upstream/volumes/db/webhooks.sql");
    let schema = source
        .lines()
        .find(|line| {
            line.trim_start()
                .starts_with("CREATE SCHEMA supabase_functions ")
        })
        .unwrap();
    let start = source
        .find("CREATE FUNCTION supabase_functions.http_request()")
        .unwrap();
    let end = source[start..].find("$function$;").unwrap() + "$function$;".len();
    success(cluster.command("createuser").arg("supabase_admin"));
    success(cluster.command("psql").args([
        "-X",
        "-w",
        "-v",
        "ON_ERROR_STOP=1",
        "-c",
        schema,
        "-c",
        &source[start..start + end],
    ]));
    let hooks = cluster.inventory();
    let app = &hooks["databases"]["postgres"];
    for field in [
        "optional_catalog_dependencies",
        "webhook_schemas",
        "optional_routine_references",
    ] {
        assert_eq!(app[field], true, "{field}");
    }
    assert_eq!(app["pg_net_extension"], false);
    assert_eq!(app["webhook_triggers"], false);
    assert_eq!(
        hooks["databases"]["_supabase"],
        both["databases"]["_supabase"]
    );
}
