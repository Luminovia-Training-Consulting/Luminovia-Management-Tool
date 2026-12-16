//! Exercise preflight binaries with synthetic inputs and no host credentials.
//! No worker is enabled and no live queue or database is required.
#![cfg(all(target_os = "linux", feature = "finance-db"))]

use std::io::Write;
use std::process::{Command, Output, Stdio};

#[path = "../src/bin/storage/auth_fences.rs"]
mod auth_fences;
const SITE: &str = "76e94c94-b3fb-45b7-84c1-faf3ee7f52a1";
fn verify(args: &[&str], facts: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_luminovia-maintenance"))
        .env_clear()
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(facts.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn schedule() -> String {
    format!("maintenance|administration-activity|t
maintenance|chat|t
maintenance|login-attempt|t
maintenance|company-course-webhook|t
publication|job|t
publication|course|t
alerts|t|t
identity|{SITE}|internal
auth-events|{SITE}|t
trigger|capture_auth_account_activity|D
password-fence|O|private|track_auth_account_password_setup|{}|CREATE TRIGGER portal_z_password_setup_after_auth_change AFTER INSERT OR UPDATE ON auth.users FOR EACH ROW EXECUTE FUNCTION private.track_auth_account_password_setup()
identity-scope|{SITE}|internal|t
profile-writer|t|t|t|t|t|t
contract-facts|user_id|uuid
offer|creation_origin|present
",auth_fences::PASSWORD)
}

#[test]
fn scheduler_requires_exactly_one_owner_for_every_fact() {
    let args = ["--verify-schedule-owners", SITE];
    let valid = schedule();
    let output = verify(&args, &valid);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"native-schedules-v2\n");
    // Database rows may arrive in any order, but duplicate owners must not
    // collapse into the same set, even when both are marked enabled.
    let reversed = valid.lines().rev().collect::<Vec<_>>().join("\n");
    assert!(verify(&args, &reversed).status.success());
    for line in valid.lines() {
        for bad in [
            valid.replace(&format!("{line}\n"), ""),
            format!("{valid}{line}\n"),
        ] {
            let output = verify(&args, &bad);
            assert!(!output.status.success(), "{line}");
            assert!(output.stdout.is_empty());
        }
    }
}

#[test]
fn mixed_installations_and_retained_schedulers_fail_closed() {
    let valid = schedule();
    for bad in [
        valid.replacen(SITE, "76e94c94-b3fb-45b7-84c1-faf3ee7f52a2", 1),
        valid.replace("company-course-webhook|t", "company-course-webhook|f"),
        valid.replace(
            "capture_auth_account_activity|D",
            "capture_auth_account_activity|O",
        ),
        valid.replace(auth_fences::PASSWORD, "unknown"),
        format!("{valid}legacy-alerts\n"),
        format!("{valid}legacy-retention\n"),
        format!("{valid}legacy-publication\n"),
    ] {
        let output = verify(&["--verify-schedule-owners", SITE], &bad);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn native_relay_requires_one_exact_service_without_legacy_credentials() {
    let service = include_str!("../src/bin/maintenance/native-relay.yml");
    let fixture = format!("services:\n{service}  # Transactional source\n  db:\n");
    let args = ["--verify-native-relay"];
    let output = verify(&args, &fixture);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"native-relay-v1\n");
    for bad in [
        format!("{fixture}{service}"),
        fixture.replace("--mail-relay\"", "--different\""),
        fixture.replace(
            "PORTAL_MAIL_RELAY_SERVICE_KEY: \"\"",
            "PORTAL_MAIL_RELAY_SERVICE_KEY: forbidden",
        ),
    ] {
        assert_ne!(bad, fixture);
        assert!(!verify(&args, &bad).status.success());
    }
}

#[test]
fn unconfigured_delivery_clients_do_not_consume_a_queue() {
    for binary in [
        env!("CARGO_BIN_EXE_luminovia-notices"),
        env!("CARGO_BIN_EXE_luminovia-push"),
    ] {
        let result = Command::new(binary)
            .env_clear()
            .arg("--run")
            .output()
            .unwrap();
        assert!(result.status.success());
        let status = String::from_utf8(result.stdout).unwrap();
        assert!(
            status.contains("\"network_calls\":0") && status.contains("disabled"),
            "{status}"
        );
    }
    // Check mode validates configuration locally and never polls a destination.
    let webhook = Command::new(env!("CARGO_BIN_EXE_luminovia-webhook"))
        .env_clear()
        .arg("--check")
        .output()
        .unwrap();
    assert!(!webhook.status.success());
}
