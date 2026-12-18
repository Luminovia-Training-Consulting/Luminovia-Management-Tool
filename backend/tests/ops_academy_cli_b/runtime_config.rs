//! Port of `scripts/runtime-academy-runtime-config.test.mjs`, handoff, and git-archive extraction.

use super::helpers::{build_rust_bin, parse_env_text, run_bin};
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::process::Command;

#[test]
fn academy_runtime_config_generates_isolated_identities_and_rejects_invalid_inputs() {
    let ops_bin = build_rust_bin("--bin", "luminovia-ops");
    let academy_bin = build_rust_bin("--bin", "luminovia-academy");
    let maint_bin = build_rust_bin("--bin", "luminovia-maintenance");

    let base = tempfile::Builder::new()
        .prefix("academy-runtime-test-")
        .tempdir()
        .expect("tempdir");
    let first_id = "9b225490-5319-4b8c-b551-e5ce93a2fafe";
    let second_id = "57baee85-c6d0-4dc5-9639-73f005bb846a";
    let r1 = base.path().join("customer");
    let r2 = base.path().join("managed");
    let r1_s = r1.to_string_lossy().into_owned();
    let r2_s = r2.to_string_lossy().into_owned();

    let env_pins = [
        ("PORTAL_ACADEMY_OPERATOR_BIN", academy_bin.to_str().unwrap()),
        ("LUMINOVIA_MAINTENANCE_BINARY", maint_bin.to_str().unwrap()),
    ];

    if !r1_s.starts_with('/') {
        let (st, _, _) = run_bin(
            &ops_bin,
            &[
                "--academy-runtime-config",
                &r1_s,
                first_id,
                "customer-self-hosted",
                "https://training.example.invalid/",
                "127.0.0.1",
            ],
            &[],
            &env_pins,
        );
        assert_ne!(st, 0);
        return;
    }

    let (st1, _, err1) = run_bin(
        &ops_bin,
        &[
            "--academy-runtime-config",
            &r1_s,
            first_id,
            "customer-self-hosted",
            "https://training.example.invalid/",
            "127.0.0.1",
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st1, 0, "init r1 failed: {err1}");

    let (st2, _, err2) = run_bin(
        &ops_bin,
        &[
            "--academy-runtime-config",
            &r2_s,
            second_id,
            "customer-managed",
            "https://managed.example.invalid",
            "127.0.0.1",
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st2, 0, "init r2 failed: {err2}");

    let id1: Value =
        serde_json::from_str(&fs::read_to_string(r1.join("installation.json")).unwrap()).unwrap();
    let id2: Value =
        serde_json::from_str(&fs::read_to_string(r2.join("installation.json")).unwrap()).unwrap();
    assert_ne!(id1["compose_project"], id2["compose_project"]);
    assert_ne!(id1["backend_network"], id2["backend_network"]);
    assert_eq!(
        id1["api_base_url"],
        "https://training.example.invalid/backend"
    );
    assert_eq!(
        id2["api_base_url"],
        "https://managed.example.invalid/backend"
    );

    let e1 = parse_env_text(&fs::read_to_string(r1.join("runtime.env")).unwrap());
    let e2 = parse_env_text(&fs::read_to_string(r2.join("runtime.env")).unwrap());
    for key in [
        "POSTGRES_PASSWORD",
        "JWT_SECRET",
        "SERVICE_ROLE_KEY",
        "SUPABASE_PUBLISHABLE_KEY",
        "S3_PROTOCOL_ACCESS_KEY_SECRET",
        "PORTAL_MAIL_RELAY_CONTROL_TOKEN",
        "GLOBAL_S3_BUCKET",
        "STORAGE_TENANT_ID",
    ] {
        assert!(e1.contains_key(key) && e2.contains_key(key));
        assert_ne!(e1[key], e2[key], "secrets must differ for {key}");
    }
    let pub1 = parse_env_text(&fs::read_to_string(r1.join("runtime.env.public.env")).unwrap());
    assert_eq!(
        pub1.keys().cloned().collect::<Vec<_>>(),
        vec!["VITE_SUPABASE_PUBLISHABLE_KEY", "VITE_SUPABASE_URL"]
    );
    assert_eq!(
        pub1["VITE_SUPABASE_PUBLISHABLE_KEY"],
        e1["SUPABASE_PUBLISHABLE_KEY"]
    );
    assert_eq!(e1["PORTAL_INVITES_ENABLED"], "false");
    assert_eq!(e1["PORTAL_TOTP_ENABLED"], "false");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&r1).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for sub in ["browser", "data", "backups"] {
            assert_eq!(
                fs::metadata(r1.join(sub)).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        for file in [
            "installation.json",
            "runtime.env",
            "runtime.env.public.env",
            "runtime.env.notification.env",
        ] {
            assert_eq!(
                fs::metadata(r1.join(file)).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    fs::write(r1.join("data/retained"), "fictional existing data").unwrap();
    let (st_dup, _, _) = run_bin(
        &ops_bin,
        &[
            "--academy-runtime-config",
            &r1_s,
            first_id,
            "customer-self-hosted",
            "https://training.example.invalid/",
            "127.0.0.1",
        ],
        &[],
        &env_pins,
    );
    assert_ne!(st_dup, 0);
    assert_eq!(
        fs::read_to_string(r1.join("data/retained")).unwrap(),
        "fictional existing data"
    );

    for bad_origin in [
        "http://example.invalid",
        "https://localhost",
        "https://127.0.0.1",
        "https://example.invalid/private",
        "https://user@example.invalid",
        "https://example.invalid:8443",
    ] {
        let new_root = base.path().join("bad");
        assert_ne!(
            run_bin(
                &ops_bin,
                &[
                    "--academy-runtime-config",
                    &new_root.to_string_lossy(),
                    first_id,
                    "customer-self-hosted",
                    bad_origin,
                    "127.0.0.1",
                ],
                &[],
                &env_pins,
            )
            .0,
            0
        );
    }
    assert_ne!(
        run_bin(
            &ops_bin,
            &[
                "--academy-runtime-config",
                &base.path().join("bad_ip").to_string_lossy(),
                first_id,
                "customer-self-hosted",
                "https://training.example.invalid",
                "::",
            ],
            &[],
            &env_pins,
        )
        .0,
        0
    );

    let keypair = crate::qa::academy::AcademyKeyPair::generate().unwrap();
    let priv_pem = keypair.private_key_pem().unwrap();
    let pub_pem = keypair.public_key_pem().unwrap();
    let handoff_root = base.path().join("handoff-runtime");
    let target = json!({
        "installation_id": first_id,
        "edition": "customer-self-hosted",
        "portal_origin": "https://handoff.example.invalid",
        "runtime_directory": handoff_root.to_string_lossy(),
        "source_revision": "c".repeat(40),
    });
    let (st_sign, signed_handoff, err_sign) = run_bin(
        &ops_bin,
        &["--academy-runtime-handoff", "sign"],
        &serde_json::to_vec(&json!({ "target": target, "private_key_pem": priv_pem })).unwrap(),
        &env_pins,
    );
    assert_eq!(st_sign, 0, "handoff sign failed: {err_sign}");
    let handoff_file = base.path().join("handoff.signed");
    let key_file = base.path().join("handoff.pub");
    fs::write(&handoff_file, &signed_handoff).unwrap();
    fs::write(&key_file, &pub_pem).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&handoff_file, fs::Permissions::from_mode(0o600)).unwrap();
        fs::set_permissions(&key_file, fs::Permissions::from_mode(0o644)).unwrap();
    }

    let (st_fh1, out_fh1, err_fh1) = run_bin(
        &ops_bin,
        &[
            "--academy-runtime-config",
            "from-handoff",
            &handoff_root.to_string_lossy(),
            &handoff_file.to_string_lossy(),
            &key_file.to_string_lossy(),
            "127.0.0.1",
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_fh1, 0, "from-handoff failed: {err_fh1}");
    assert_eq!(
        serde_json::from_str::<Value>(&out_fh1).unwrap()["status"],
        "initialized"
    );
    let (st_fh2, out_fh2, err_fh2) = run_bin(
        &ops_bin,
        &[
            "--academy-runtime-config",
            "from-handoff",
            &handoff_root.to_string_lossy(),
            &handoff_file.to_string_lossy(),
            &key_file.to_string_lossy(),
            "127.0.0.1",
        ],
        &[],
        &env_pins,
    );
    assert_eq!(st_fh2, 0, "from-handoff retry failed: {err_fh2}");
    assert_eq!(
        serde_json::from_str::<Value>(&out_fh2).unwrap()["status"],
        "already-initialized"
    );
}

#[test]
fn extract_git_archive_exports_exact_head_tree() {
    let ops_bin = build_rust_bin("--bin", "luminovia-ops");
    let repo = tempfile::tempdir().expect("tempdir");
    let dest = tempfile::tempdir().expect("dest");
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(repo.path())
            .output()
            .expect("git");
        assert!(out.status.success(), "git {:?} failed", args);
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    run_git(&["init", "-q"]);
    fs::write(repo.path().join("tracked.txt"), "hello archive\n").unwrap();
    run_git(&["add", "tracked.txt"]);
    run_git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-qm",
        "init",
    ]);
    let head = run_git(&["rev-parse", "HEAD"]);
    fs::write(repo.path().join("untracked.txt"), "ignored\n").unwrap();

    let path_env = std::env::var("PATH").unwrap_or_default();
    let (st, _, err) = run_bin(
        &ops_bin,
        &[
            "--extract-git-archive",
            &repo.path().to_string_lossy(),
            &head,
            &dest.path().to_string_lossy(),
        ],
        &[],
        &[("PATH", &path_env)],
    );
    assert_eq!(st, 0, "--extract-git-archive failed: {err}");
    let mut got = String::new();
    fs::File::open(dest.path().join("tracked.txt"))
        .unwrap()
        .read_to_string(&mut got)
        .unwrap();
    assert_eq!(got, "hello archive\n");
    assert!(!dest.path().join("untracked.txt").exists());
}
