//! Exercise the real bootstrap files against a private, disposable Unix socket.
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
};

fn verified_script(name: &str) -> &'static str {
    use std::sync::LazyLock;
    fn snapshot(profile: &str) -> Value {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(3)
            .unwrap()
            .canonicalize()
            .unwrap();
        let output = success(
            Command::new(env!("CARGO_BIN_EXE_migration-history"))
                .arg("release-bootstrap")
                .arg(root)
                .arg(profile),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    static NATIVE: LazyLock<Value> = LazyLock::new(|| snapshot("5"));
    static MIXED: LazyLock<Value> = LazyLock::new(|| snapshot("mixed"));
    let files = match name {
        "logs.sql" | "pooler.sql" | "webhooks.sql" => &MIXED,
        _ => &NATIVE,
    };
    files[format!("deploy/hostinger/supabase/upstream/volumes/db/{name}")]
        .as_str()
        .unwrap()
}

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
            .env("POSTGRES_PASSWORD", "disposable-fixture-only")
            .env("JWT_EXP", "3600")
            .env("PGDATABASE", "postgres");
        cmd
    }
    fn init(&self, name: &str) {
        let script = self.0.path().join(name);
        std::fs::write(&script, verified_script(name)).unwrap();
        success(
            self.command("psql")
                .args(["-X", "-w", "-v", "ON_ERROR_STOP=1", "-f"])
                .arg(script),
        );
    }
    fn bootstrap(&self, owner: &str, seconds: &str, expected: &[&str]) {
        let result = self
            .command(env!("CARGO_BIN_EXE_migration-history"))
            .args(["bootstrap-inventory", owner, seconds])
            .output()
            .unwrap();
        assert_eq!(result.status.success(), expected.is_empty());
        for stream in [&result.stdout, &result.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains("disposable-fixture-only"));
        }
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["catalog_matches"], expected.is_empty());
        assert_eq!(report["credentials_verified"], false);
        assert_eq!(report["retirement_authorized"], false);
        let checks = report["checks"].as_object().unwrap();
        assert_eq!(checks.len(), 9);
        assert_eq!(
            checks.values().filter(|v| **v == false).count(),
            expected.len()
        );
        for key in expected {
            assert_eq!(checks[*key], false);
        }
    }

    fn check_preflight(&self) {
        let bytes = success(
            self.command(env!("CARGO_BIN_EXE_migration-history"))
                .arg("capture-plan"),
        );
        let plan: Value = serde_json::from_slice(&bytes.stdout).unwrap();
        let probe = |key: &str| {
            let query = plan["preflight"][key].as_str().unwrap();
            let output = success(
                self.command("psql")
                    .env("PGOPTIONS", "-c default_transaction_read_only=on")
                    .args(["-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1", "-c", query]),
            );
            String::from_utf8(output.stdout).unwrap()
        };
        let version = probe("version").trim().parse::<u32>().unwrap();
        assert!(version >= 170000);
        let rows = |key: &str| {
            probe(key)
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .collect::<Vec<_>>()
        };
        let names = rows("databases");
        assert_eq!(names.len(), 3);
        for expected in ["_supabase", "postgres", "template1"] {
            assert!(names.iter().any(|row| row["name"] == expected));
        }
        for key in ["collations", "databaseCollations"] {
            for row in rows(key) {
                assert!(row["stored"].is_string());
                assert_eq!(row["stored"], row["actual"]);
            }
        }
    }

    fn fingerprint(&self) -> String {
        let bytes = success(
            self.command(env!("CARGO_BIN_EXE_migration-history"))
                .arg("capture-plan"),
        );
        let plan: Value = serde_json::from_slice(&bytes.stdout).unwrap();
        let script = self.0.path().join("preflight.psql");
        std::fs::write(&script, plan["preflight"]["fingerprint"].as_str().unwrap()).unwrap();
        let output = success(self.command("psql")
            .env("PGOPTIONS", r"-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\ read -c search_path=pg_catalog,pg_temp -c timezone=UTC -c extra_float_digits=3")
            .args(["-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1", "-1", "-f"]).arg(script));
        let stream = std::str::from_utf8(&output.stdout).unwrap();
        assert!(stream.starts_with("roles\n") && stream.ends_with("end\n"));
        for line in stream.lines() {
            if !matches!(
                line,
                "roles"
                    | "memberships"
                    | "roleSettings"
                    | "functions"
                    | "tables"
                    | "policies"
                    | "end"
            ) {
                let hex = line.strip_prefix("table:").unwrap_or(line);
                assert!(hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
        migration_history::sha256(&output.stdout)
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
    let pg_net = std::env::var("LUMINOVIA_TEST_PG_NET").as_deref() == Ok("1");
    let preload = if pg_net {
        " -c shared_preload_libraries=pg_net"
    } else {
        ""
    };
    let cluster = Cluster(tempfile::tempdir().unwrap());
    // pg_ctl passes -o to a shell. Only simple absolute Unix paths are safe.
    let path = cluster.0.path();
    assert!(
        path.is_absolute()
            && path
                .as_os_str()
                .as_encoded_bytes()
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(b))
    );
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
            .arg(format!("-h '' -k {}{preload}", cluster.0.path().display()))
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
    cluster.check_preflight();
    cluster.init("realtime.sql");
    let roles = [
        "authenticator",
        "pgbouncer",
        "supabase_auth_admin",
        "supabase_functions_admin",
        "supabase_storage_admin",
    ];
    cluster.init("jwt.sql");
    cluster.bootstrap("postgres", "3600", &roles);
    for role in roles {
        success(cluster.command("createuser").args(["--login", role]));
    }
    let before = cluster.fingerprint();
    assert_eq!(before, cluster.fingerprint());
    cluster.init("roles.sql");
    assert_ne!(before, cluster.fingerprint());
    cluster.bootstrap("postgres", "3600", &[]);
    cluster.bootstrap(
        "postgres",
        "7200",
        &["jwt_database_default", "jwt_effective"],
    );
    cluster.bootstrap(
        "authenticator",
        "3600",
        &["system_database_owner", "realtime_schema_owner"],
    );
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

    success(cluster.command("createuser").arg("supabase_admin"));
    if pg_net {
        success(cluster.command("psql").args(["-X","-w","-v","ON_ERROR_STOP=1","-c","CREATE SCHEMA extensions; CREATE ROLE anon; CREATE ROLE authenticated; CREATE ROLE service_role;"]));
        cluster.init("webhooks.sql");
    } else {
        // PostgreSQL alone does not ship pg_net. Install the original schema and
        // trigger function definition without invoking it or enabling networking.
        let source = verified_script("webhooks.sql");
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
    }
    let hooks = cluster.inventory();
    let app = &hooks["databases"]["postgres"];
    for field in [
        "optional_catalog_dependencies",
        "webhook_schemas",
        "optional_routine_references",
    ] {
        assert_eq!(app[field], true, "{field}");
    }
    assert_eq!(app["pg_net_extension"], pg_net);
    assert_eq!(app["webhook_triggers"], pg_net);
    assert_eq!(
        hooks["databases"]["_supabase"],
        both["databases"]["_supabase"]
    );
}
