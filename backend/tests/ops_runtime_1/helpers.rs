//! Shared helpers for the batch-1 runtime tests.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{
    Signer as _, SigningKey, VerifyingKey,
    pkcs8::{EncodePrivateKey as _, EncodePublicKey as _, spki::der::pem::LineEnding},
};
use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("backend manifest has repo parent")
        .to_path_buf()
}

pub fn is_portal_test_mode() -> bool {
    std::env::var("PORTAL_TEST_MODE").ok().as_deref() == Some("1")
}

pub fn require_portal_test_mode(suite: &str) -> bool {
    if is_portal_test_mode() {
        return true;
    }
    eprintln!("SKIP {suite}: set PORTAL_TEST_MODE=1 to run Docker/Supabase integration tests.");
    false
}

pub fn academy_bin() -> &'static str {
    env!("CARGO_BIN_EXE_luminovia-academy")
}

pub fn maintenance_bin() -> &'static str {
    env!("CARGO_BIN_EXE_luminovia-maintenance")
}

pub fn ops_bin() -> &'static str {
    env!("CARGO_BIN_EXE_luminovia-ops")
}

pub fn write_tree_file(root: &Path, relative: &str, bytes: &[u8]) {
    let target = root.join(relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(&target, bytes).expect("write fixture file");
}

pub fn run_bin(
    bin: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
    envs: &[(&str, &str)],
    cwd: Option<&Path>,
) -> Output {
    let mut cmd = Command::new(bin);
    cmd.env_clear()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    for key in ["SystemRoot", "SYSTEMROOT", "WINDIR"] {
        if let Some(val) = std::env::var_os(key) {
            cmd.env(key, val);
        }
    }
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    for (k, v) in envs {
        cmd.env(k, v);
    }
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().expect("spawn binary");
    if let Some(input) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin.write_all(input).expect("write stdin");
    }
    child.wait_with_output().expect("wait for binary")
}

pub fn generate_ed25519_keypair() -> (SigningKey, VerifyingKey, String, String) {
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).expect("os csprng");
    let signing = SigningKey::from_bytes(&secret);
    let verifying = signing.verifying_key();
    let private_pem = signing
        .to_pkcs8_pem(LineEnding::LF)
        .expect("pkcs8 pem")
        .to_string();
    let public_pem = verifying
        .to_public_key_pem(LineEnding::LF)
        .expect("spki pem");
    (signing, verifying, private_pem, public_pem)
}

pub fn sign_academy_licence(terms: &Value, signing: &SigningKey) -> String {
    let wire = serde_json::to_string(terms).expect("serialize licence terms");
    let message = URL_SAFE_NO_PAD.encode(wire.as_bytes());
    let payload = format!("Luminovia Academy Licence v1\n{message}");
    let signature = signing.sign(payload.as_bytes());
    format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

pub fn jwt_with_role(role: &str) -> String {
    let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256"}"#);
    let payload = URL_SAFE_NO_PAD.encode(format!(r#"{{"role":"{role}"}}"#));
    format!("{header}.{payload}.fictional")
}
