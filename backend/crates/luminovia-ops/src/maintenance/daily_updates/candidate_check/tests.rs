use super::{
    CandidateCheckOptions, CandidateScope, OWNERSHIP_LABEL,
    catalogue::render_catalogue_restore_sql,
    check_candidate,
    compose::{
        assert_candidate_configuration, candidate_database_command, candidate_database_options,
        expected_service_names,
    },
    config::{
        allocate_candidate_ports, candidate_certificate_arguments, clean_candidate_environment,
        generate_candidate_env, relative_from,
    },
    diagnostics::{
        candidate_command_failure, candidate_container_health_diagnostics,
        candidate_database_memory_diagnostics, candidate_service_diagnostics,
        changed_runtime_services, financial_probe_receipt, format_github_actions_error_annotation,
    },
    migrations::{accepted_baseline_migrations, baseline_fixture_migrations},
    suites::{
        build_candidate_child_env, candidate_template_name, discover_candidate_test_targets,
        parse_artifact_executable_from_cargo_json, verify_jwks_payload,
    },
};
use crate::maintenance::daily_updates::runner::repo_root;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[test]
fn deferred_legacy_migrations_match_previous_baseline_rules() {
    let old = "20261124055710_support_chf_currency.sql".to_owned();
    let broken = "20261124062130_course_run_creation_origin.sql".to_owned();
    let repair = "20261124072614_protect_course_run_origin_for_service_writes.sql".to_owned();
    let unknown = "20261124072615_additional_baseline_schema.sql".to_owned();
    let unaccepted = "20261128123600_include_discovery_status_projection.sql".to_owned();

    assert_eq!(
        baseline_fixture_migrations(std::slice::from_ref(&old)).unwrap(),
        vec![old.clone()]
    );
    assert_eq!(
        baseline_fixture_migrations(&[old.clone(), broken.clone()]).unwrap(),
        vec![old.clone()]
    );
    assert_eq!(
        baseline_fixture_migrations(&[
            old.clone(),
            broken.clone(),
            repair.clone(),
            unknown.clone()
        ])
        .unwrap(),
        vec![old.clone(), broken.clone(), repair, unknown.clone()]
    );
    assert_eq!(
        baseline_fixture_migrations(&[old.clone(), unaccepted.clone()]).unwrap(),
        vec![old.clone()]
    );
    assert!(
        baseline_fixture_migrations(&[old, broken, unknown])
            .unwrap_err()
            .contains("requires the exact final baseline migration")
    );

    let scanner_free = vec![
        "20261128123500_bound_job_discovery_authorization.sql".to_owned(),
        "20261201120000_file_format_validation_only.sql".to_owned(),
        "20261203143200_preserve_nonbillable_company_request_amounts.sql".to_owned(),
    ];
    assert_eq!(accepted_baseline_migrations(&scanner_free), scanner_free);
    assert_eq!(
        baseline_fixture_migrations(&scanner_free).unwrap(),
        scanner_free
    );
}

#[test]
fn crash_diagnostics_preserve_primary_signal_and_redact_secrets() {
    let secret = "fictional-candidate-password-12345";
    let token = "eyJmaWN0aW9uYWw.eyJmaXh0dXJlLnVzZXI.signature";
    let mut lines = vec![
        format!(
            "2026-11-17 LOG: server process (PID 42) was terminated by signal 11: Segmentation fault {secret}"
        ),
        format!("2026-11-17 LOG: statement: SELECT 'FATAL: private SQL {secret}'"),
    ];
    for i in 0..30 {
        lines.push(format!("FATAL: recovery {i} {secret} {token}"));
    }
    let logs = lines.join("\n");
    let out = candidate_service_diagnostics("db", &logs, &[secret.to_owned()]);
    assert_eq!(out.len(), 20);
    assert_eq!(out[0], "PostgreSQL server process terminated by signal 11");
    assert!(out.last().unwrap().contains("recovery 29"));
    assert!(out.iter().all(|l| l.len() <= 500));
    let serialized = serde_json::to_string(&out).unwrap();
    assert!(!serialized.contains(secret));
    assert!(!serialized.contains(token));
    assert!(!serialized.contains("statement:"));

    let web_logs = format!(
        "WARNING: Service resource pressure for {secret}\nERROR: Service health update failed"
    );
    assert_eq!(
        candidate_service_diagnostics("web", &web_logs, &[secret.to_owned()]),
        vec![
            "WARNING: Service resource pressure for [redacted]".to_owned(),
            "ERROR: Service health update failed".to_owned(),
        ]
    );
}

#[test]
fn database_options_and_memory_health_diagnostics() {
    let cmd = vec![
        "postgres".to_owned(),
        "-c".to_owned(),
        "log_min_messages=fatal".to_owned(),
        "-c".to_owned(),
        "max_connections=60".to_owned(),
    ];
    assert_eq!(
        candidate_database_command(Some(&cmd)).unwrap(),
        vec![
            "postgres".to_owned(),
            "-c".to_owned(),
            "log_min_messages=log".to_owned(),
            "-c".to_owned(),
            "max_connections=120".to_owned(),
        ]
    );
    let kvm2_cmd = vec![
        "postgres".to_owned(),
        "-c".to_owned(),
        "log_min_messages=warning".to_owned(),
        "-c".to_owned(),
        "shared_buffers=1GB".to_owned(),
        "-c".to_owned(),
        "effective_cache_size=3GB".to_owned(),
        "-c".to_owned(),
        "max_connections=100".to_owned(),
    ];
    assert_eq!(
        candidate_database_command(Some(&kvm2_cmd)).unwrap(),
        vec![
            "postgres".to_owned(),
            "-c".to_owned(),
            "log_min_messages=log".to_owned(),
            "-c".to_owned(),
            "shared_buffers=256MB".to_owned(),
            "-c".to_owned(),
            "effective_cache_size=1GB".to_owned(),
            "-c".to_owned(),
            "max_connections=120".to_owned(),
        ]
    );
    let high_conn_cmd = vec![
        "postgres".to_owned(),
        "-c".to_owned(),
        "max_connections=200".to_owned(),
    ];
    assert_eq!(
        candidate_database_command(Some(&high_conn_cmd)).unwrap(),
        high_conn_cmd
    );
    let db = json!({ "mem_limit": 384 * 1024 * 1024, "command": cmd });
    let updated = candidate_database_options(&db);
    assert_eq!(updated["mem_limit"].as_u64(), Some(1024 * 1024 * 1024));
    let low_pids = json!({ "mem_limit": 1536 * 1024 * 1024, "pids_limit": 256, "command": cmd });
    assert_eq!(
        candidate_database_options(&low_pids)["pids_limit"].as_u64(),
        Some(1024)
    );
    let large = json!({ "mem_limit": 1536 * 1024 * 1024, "pids_limit": 2048, "command": cmd });
    let large_updated = candidate_database_options(&large);
    assert_eq!(
        large_updated["mem_limit"].as_u64(),
        Some(1536 * 1024 * 1024)
    );
    assert_eq!(large_updated["pids_limit"].as_u64(), Some(2048));
    let kvm2_db = json!({
        "mem_limit": 3u64 * 1024 * 1024 * 1024,
        "shm_size": 512u64 * 1024 * 1024,
        "command": kvm2_cmd
    });
    let kvm2_updated = candidate_database_options(&kvm2_db);
    assert_eq!(kvm2_updated["mem_limit"].as_u64(), Some(1536 * 1024 * 1024));
    assert_eq!(kvm2_updated["shm_size"].as_u64(), Some(256 * 1024 * 1024));
    assert_eq!(kvm2_updated["command"][4], "shared_buffers=256MB");
    assert_eq!(kvm2_updated["command"][6], "effective_cache_size=1GB");

    let nvme_cmd = vec![
        "postgres".to_owned(),
        "-c".to_owned(),
        "log_min_messages=warning".to_owned(),
        "-c".to_owned(),
        "shared_buffers=1536MB".to_owned(),
        "-c".to_owned(),
        "effective_cache_size=4GB".to_owned(),
        "-c".to_owned(),
        "work_mem=12MB".to_owned(),
        "-c".to_owned(),
        "maintenance_work_mem=256MB".to_owned(),
        "-c".to_owned(),
        "max_connections=80".to_owned(),
        "-c".to_owned(),
        "effective_io_concurrency=200".to_owned(),
        "-c".to_owned(),
        "random_page_cost=1.1".to_owned(),
        "-c".to_owned(),
        "jit=off".to_owned(),
        "-c".to_owned(),
        "wal_buffers=16MB".to_owned(),
        "-c".to_owned(),
        "checkpoint_completion_target=0.9".to_owned(),
        "-c".to_owned(),
        "min_wal_size=512MB".to_owned(),
        "-c".to_owned(),
        "max_wal_size=2GB".to_owned(),
        "-c".to_owned(),
        "pg_stat_statements.track=top".to_owned(),
    ];
    let nvme_db = json!({
        "mem_limit": 4500u64 * 1024 * 1024,
        "shm_size": 2u64 * 1024 * 1024 * 1024,
        "command": nvme_cmd
    });
    let nvme_updated = candidate_database_options(&nvme_db);
    assert_eq!(nvme_updated["mem_limit"].as_u64(), Some(1536 * 1024 * 1024));
    assert_eq!(nvme_updated["shm_size"].as_u64(), Some(256 * 1024 * 1024));
    assert_eq!(nvme_updated["command"][2], "log_min_messages=log");
    assert_eq!(nvme_updated["command"][4], "shared_buffers=256MB");
    assert_eq!(nvme_updated["command"][6], "effective_cache_size=1GB");
    assert_eq!(nvme_updated["command"][12], "max_connections=120");

    let mem_diag = candidate_database_memory_diagnostics(
        &json!({ "HostConfig": { "Memory": 402_653_184 }, "State": { "OOMKilled": false } }),
        "low 0\noom 3\noom_kill 1\noom 9999999999999999\n",
    );
    assert_eq!(
        mem_diag,
        json!({ "containerOomKilled": false, "limitBytes": 402_653_184, "oom": 3, "oom_kill": 1 })
    );

    let health = candidate_container_health_diagnostics(
        "storage",
        &json!({
            "State": {
                "Health": {
                    "Status": "unhealthy",
                    "Log": [
                        { "ExitCode": 0, "Output": "secret" },
                        { "ExitCode": 1 },
                        { "ExitCode": -1 },
                        { "ExitCode": 3 },
                        { "ExitCode": 4 },
                        { "ExitCode": 5 }
                    ]
                },
                "OOMKilled": true
            }
        }),
    )
    .unwrap();
    assert_eq!(
        health,
        json!({
            "healthStatus": "unhealthy",
            "probeExitCodes": [1, -1, 3, 4, 5],
            "oomKilled": true
        })
    );
    assert!(candidate_container_health_diagnostics("db", &json!({})).is_err());
}

#[test]
fn candidate_command_failure_bounds_and_redacts_secrets() {
    let secret = "fictional-candidate-password-12345";
    let token = "eyJmaWN0aW9uYWw.eyJmaXh0dXJlLnVzZXI.signature";
    let key = "sb_secret_fictional_fixture_key";
    let stderr = format!(
        "PRIMARY_BUSINESS_ASSERTION {secret} {token} {key}\n{}\nFINAL_OWNED_CLEANUP_ASSERTION {secret}",
        ".".repeat(20_000)
    );
    let msg = candidate_command_failure(
        "fixture-child",
        &stderr,
        "Fictional failed child output",
        &[secret.to_owned()],
    );
    assert!(msg.contains("PRIMARY_BUSINESS_ASSERTION"));
    assert!(msg.contains("FINAL_OWNED_CLEANUP_ASSERTION"));
    assert!(msg.contains("diagnostic middle omitted"));
    assert!(msg.contains("[redacted JWT]"));
    assert!(msg.contains("[redacted key]"));
    assert!(!msg.contains(secret));
    assert!(!msg.contains(token));
    assert!(!msg.contains(key));
    assert!(msg.chars().count() <= "Candidate operation failed: fixture-child ".len() + 12_000);
}

fn valid_config_fixture(project: &str, scope: &CandidateScope) -> Value {
    let mut services = Map::new();
    for &name in expected_service_names() {
        services.insert(
            name.to_owned(),
            json!({
                "image": format!("official/example:1@sha256:{}", "a".repeat(64)),
                "labels": { OWNERSHIP_LABEL: project },
                "networks": { "backend": {} },
                "ports": [],
                "environment": {},
                "volumes": [],
            }),
        );
    }
    services["auth"]["environment"]["GOTRUE_SMTP_HOST"] = json!("mailpit");
    services["mailpit"]["environment"]["MP_SMTP_AUTH_ACCEPT_ANY"] = json!("true");
    services["db"]["container_name"] = json!(format!("supabase_db_{project}"));
    services["web"]["ports"] = json!([
        { "host_ip": "127.0.0.1", "published": "42001" },
        { "host_ip": "127.0.0.1", "published": "42002" },
        { "host_ip": "127.0.0.1", "published": "42003" },
    ]);
    json!({
        "services": Value::Object(services),
        "networks": { "backend": { "name": scope.network } },
        "volumes": {
            "cache": {
                "name": format!("{project}_cache"),
                "labels": { OWNERSHIP_LABEL: project },
            }
        }
    })
}

#[test]
fn candidate_boundary_accepts_only_isolated_topology() {
    let project = format!("luminovia-portal-test-{}", "a".repeat(24));
    let abs_dir = if cfg!(windows) {
        PathBuf::from(r"C:\tmp\fictional-candidate-fixture")
    } else {
        PathBuf::from("/tmp/fictional-candidate-fixture")
    };
    let scope = CandidateScope {
        project: project.clone(),
        network: format!("{project}-backend"),
        directory: abs_dir,
    };
    let cfg = valid_config_fixture(&project, &scope);
    assert!(assert_candidate_configuration(&cfg, &scope, false).is_ok());

    let mut bad_port = cfg.clone();
    bad_port["services"]["web"]["ports"][0]["host_ip"] = json!("0.0.0.0");
    assert!(assert_candidate_configuration(&bad_port, &scope, false).is_err());

    let mut mutable_img = cfg.clone();
    mutable_img["services"]["storage"]["image"] = json!("supabase/storage-api:latest");
    assert!(assert_candidate_configuration(&mutable_img, &scope, false).is_err());

    let mut escaped_bind = cfg.clone();
    escaped_bind["services"]["db"]["volumes"] = json!([{
        "type": "bind",
        "source": "/opt/luminovia-portal/data/postgres",
        "target": "/var/lib/postgresql/data",
    }]);
    assert!(assert_candidate_configuration(&escaped_bind, &scope, false).is_err());

    let mut bad_smtp = cfg.clone();
    bad_smtp["services"]["auth"]["environment"]["GOTRUE_SMTP_HOST"] =
        json!("real-smtp.example.invalid");
    assert!(assert_candidate_configuration(&bad_smtp, &scope, false).is_err());
}

#[test]
fn runtime_change_receipts_and_financial_receipt_validation() {
    let prev = BTreeMap::from([
        ("auth".to_owned(), "auth@sha256:old".to_owned()),
        ("clamav".to_owned(), "clamav@sha256:old".to_owned()),
        ("db".to_owned(), "db@sha256:same".to_owned()),
    ]);
    let next = BTreeMap::from([
        ("auth".to_owned(), "auth@sha256:new".to_owned()),
        ("db".to_owned(), "db@sha256:same".to_owned()),
        ("functions".to_owned(), "functions@sha256:new".to_owned()),
    ]);
    assert_eq!(
        changed_runtime_services(&prev, &next),
        vec!["auth", "clamav", "functions"]
    );

    let valid_receipt = json!({
        "kind": "accepted-financial-witness",
        "phase": "--create",
        "claims": 2,
        "invoices": 1,
        "commissioned": true,
        "snapshotSha256": "a".repeat(64),
        "foreignDenied": true,
    });
    assert!(financial_probe_receipt(&format!("PASS scoped\n{valid_receipt}"), "--create").is_ok());
    let mut wrong_phase = valid_receipt.clone();
    wrong_phase["phase"] = json!("--verify");
    assert!(financial_probe_receipt(&wrong_phase.to_string(), "--create").is_err());
    assert!(financial_probe_receipt("PASS legacy witness", "--create").is_err());
}

#[test]
fn allocate_ports_returns_three_distinct_loopback_ports() {
    let ports = allocate_candidate_ports().unwrap();
    let set = BTreeSet::from([ports.public, ports.api, ports.mail]);
    assert_eq!(set.len(), 3);
    assert!(ports.public > 0 && ports.api > 0 && ports.mail > 0);
}

#[test]
fn certificate_args_require_leaf_ca_false_for_rustls_and_openssl() {
    let dir = tempfile::tempdir().unwrap();
    let args = candidate_certificate_arguments(dir.path());
    assert!(
        args.iter()
            .any(|a| a == "basicConstraints=critical,CA:FALSE")
    );
    assert!(args.iter().any(|a| a == "subjectAltName=IP:127.0.0.1"));
}

#[test]
fn generate_candidate_env_produces_rust_native_selfhost_configuration() {
    let dir = tempfile::Builder::new()
        .prefix("luminovia-candidate-")
        .tempdir()
        .unwrap();
    let env_file = dir.path().join("selfhost.env");
    let mut secrets = Vec::new();
    let server = generate_candidate_env(
        dir.path(),
        &env_file,
        "https://127.0.0.1:44001",
        "luminovia-portal-test-aaaaaaaaaaaaaaaaaaaaaaaa-backend",
        &mut secrets,
    )
    .unwrap();
    assert_eq!(
        server.get("PORTAL_DOMAIN").map(String::as_str),
        Some("candidate.invalid")
    );
    assert_eq!(server.get("SMTP_HOST").map(String::as_str), Some("mailpit"));
    assert_eq!(
        server
            .get("PORTAL_MAIL_TEMPLATE_ORIGIN")
            .map(String::as_str),
        Some("http://web:8080")
    );
    assert!(
        server
            .get("SERVICE_ROLE_KEY")
            .is_some_and(|s| !s.is_empty())
    );
    assert!(!secrets.is_empty());
    let written = fs::read_to_string(&env_file).unwrap();
    assert!(written.contains("PORTAL_DOMAIN='candidate.invalid'\n"));
}

#[test]
fn rust_test_target_discovery_and_cargo_artifact_parsing() {
    let dir = tempfile::tempdir().unwrap();
    let backend = dir.path().join("backend");
    fs::create_dir_all(backend.join("tests/api")).unwrap();
    fs::create_dir_all(backend.join("tests/db")).unwrap();
    fs::write(backend.join("Cargo.toml"), "[package]\nname=\"t\"\n").unwrap();
    fs::write(backend.join("tests/api/main.rs"), "").unwrap();
    fs::write(backend.join("tests/db/main.rs"), "").unwrap();
    fs::write(backend.join("tests/qa_smoke.rs"), "").unwrap();

    let empty_env = BTreeMap::new();
    let targets = discover_candidate_test_targets(dir.path(), None, &empty_env).unwrap();
    let names: Vec<&str> = targets.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["db", "api", "qa_smoke"]);
    assert_eq!(targets[0].threads, 4);
    assert_eq!(targets[1].threads, 1);

    let custom = discover_candidate_test_targets(dir.path(), Some("api, db"), &empty_env).unwrap();
    assert_eq!(
        custom.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        vec!["api", "db"]
    );
    assert!(discover_candidate_test_targets(dir.path(), Some("../bad"), &empty_env).is_err());

    let cargo_json = "\
{\"reason\":\"compiler-artifact\",\"target\":{\"name\":\"luminovia-backend\"},\"executable\":null}\n\
{\"reason\":\"compiler-artifact\",\"target\":{\"name\":\"api\"},\"executable\":\"/tmp/target/debug/deps/api-1234\"}\n";
    assert_eq!(
        parse_artifact_executable_from_cargo_json(cargo_json, "api").unwrap(),
        PathBuf::from("/tmp/target/debug/deps/api-1234")
    );
    assert!(parse_artifact_executable_from_cargo_json(cargo_json, "missing").is_err());
}

#[test]
fn candidate_child_env_and_jwks_and_catalogue_restore_sql() {
    let dir = tempfile::tempdir().unwrap();
    let project = format!("luminovia-portal-test-{}", "b".repeat(24));
    let clean = clean_candidate_environment("unix:///var/run/docker.sock");
    assert!(!clean.contains_key("NODE_EXTRA_CA_CERTS"));
    let fixture = BTreeMap::from([(
        "SUPABASE_URL".to_owned(),
        "https://127.0.0.1:44002".to_owned(),
    )]);
    let child = build_candidate_child_env(&clean, &fixture, dir.path(), &project);
    assert_eq!(child.get("PORTAL_TEST_MODE").map(String::as_str), Some("1"));
    assert_eq!(
        child.get("PORTAL_CANDIDATE_OWNER").map(String::as_str),
        Some(project.as_str())
    );
    assert_eq!(
        child.get("PORTAL_DB_CONTAINER").map(String::as_str),
        Some(format!("supabase_db_{project}").as_str())
    );
    assert_eq!(
        child.get("PORTAL_TEST_ROOT").map(String::as_str),
        Some(dir.path().to_string_lossy().as_ref())
    );
    assert_eq!(
        candidate_template_name(&project).unwrap(),
        format!("portal_test_template_{}", "b".repeat(8))
    );
    let fallback_tpl = candidate_template_name("luminovia-portal-test-NOTHEX!").unwrap();
    let fallback_hex = fallback_tpl
        .strip_prefix("portal_test_template_")
        .expect("template prefix");
    assert_eq!(fallback_hex.len(), 8);
    assert!(
        fallback_hex
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    );

    assert!(verify_jwks_payload(&json!({ "keys": [{ "kty": "EC", "x": "1" }] })).is_ok());
    assert!(verify_jwks_payload(&json!({ "keys": [{ "kty": "EC", "d": "secret" }] })).is_err());
    assert!(verify_jwks_payload(&json!({ "keys": [] })).is_err());

    let data_dir = {
        let relocated = repo_root().join("backend/data");
        if relocated.join("course-building-blocks.json").is_file() {
            relocated
        } else {
            repo_root().join("data")
        }
    };
    if data_dir.join("course-building-blocks.json").is_file() {
        let sql = render_catalogue_restore_sql(&data_dir).unwrap();
        assert!(sql.contains(r#"INSERT INTO "public"."building_blocks""#));
        assert!(sql.contains(r#"INSERT INTO "public"."building_block_sources""#));
        assert!(sql.contains(r#"INSERT INTO "public"."course_templates""#));
        assert!(sql.contains("ON CONFLICT (\"id\") DO NOTHING"));
    }

    let base = std::path::Path::new("/tmp/candidate-base");
    assert_eq!(
        relative_from(
            base,
            std::path::Path::new("/tmp/candidate-base/sub/../inside")
        ),
        Some(PathBuf::from("inside"))
    );
    assert_eq!(
        relative_from(
            base,
            std::path::Path::new("/tmp/candidate-base/sub/../../escape")
        ),
        Some(PathBuf::from("../escape"))
    );
    #[cfg(windows)]
    assert_eq!(
        relative_from(
            std::path::Path::new(r"\\?\C:\tmp\candidate-base"),
            std::path::Path::new(r"c:\tmp\other\proof.json")
        ),
        Some(PathBuf::from(r"..\other\proof.json"))
    );
}

#[tokio::test]
async fn check_candidate_fails_closed_before_docker_on_missing_or_inside_proof_output() {
    let err = check_candidate(CandidateCheckOptions {
        baseline_root: None,
        candidate_root: None,
        baseline_commit: None,
        proof_output: None,
    })
    .await
    .unwrap_err();
    assert!(err.contains("baseline"));

    let dir = tempfile::tempdir().unwrap();
    let err = check_candidate(CandidateCheckOptions {
        baseline_root: Some(dir.path().to_path_buf()),
        candidate_root: Some(dir.path().to_path_buf()),
        baseline_commit: Some("a".repeat(40)),
        proof_output: Some(dir.path().join("proof.json")),
    })
    .await
    .unwrap_err();
    assert!(err.contains("outside source checkouts"));
}

#[test]
fn format_github_actions_error_annotation_redacts_escapes_and_bounds() {
    let secret = "fictional-candidate-password-12345";
    let token = "eyJmaWN0aW9uYWw.eyJmaXh0dXJlLnVzZXI.signature";
    let key = "sb_secret_fictional_fixture_key";
    let short = format!("Candidate operation failed: api 100%\n{secret}\r\n{token} {key}");
    let short_annotation = format_github_actions_error_annotation(&short, &[secret.to_owned()]);
    assert!(short_annotation.starts_with("::error title=candidate-check::"));
    assert!(short_annotation.contains("100%25%0A[redacted]%0D%0A[redacted JWT] [redacted key]"));
    assert!(!short_annotation.contains(secret));
    assert!(!short_annotation.contains(token));
    assert!(!short_annotation.contains(key));

    let long_msg = format!(
        "Candidate operation failed: /tmp/api-bin header {secret}\n{}\nfailures:\n    api_example_failure\ntest result: FAILED. 1 failed; 64 passed",
        "ä".repeat(2_500)
    );
    let long_annotation = format_github_actions_error_annotation(&long_msg, &[secret.to_owned()]);
    assert!(long_annotation.starts_with("::error title=candidate-check::"));
    assert!(long_annotation.contains("Candidate operation failed: /tmp/api-bin header [redacted]"));
    assert!(long_annotation.contains("%0A...%0A"));
    assert!(long_annotation.contains("failures:%0A    api_example_failure%0Atest result: FAILED"));
    assert!(!long_annotation.contains(secret));
    assert!(long_annotation.chars().count() < 2_100);
}
