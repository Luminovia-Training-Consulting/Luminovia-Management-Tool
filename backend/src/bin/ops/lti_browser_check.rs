//! Isolated LTI browser fixture with ephemeral RSA-2048 signing key.
//!
//! Ported from `scripts/lti-browser-check.mjs`.

use super::local_ops::{assert_local_docker, clean_environment, private_directory, private_write};
use super::runtime_test_config::frontend_tool_bin;
use super::runtime_test_exec::{copy_dir_filtered, link_node_modules, run_command};
use super::runtime_test_lock::allocate_test_service_ports;
use super::runtime_test_snapshot::{
    assert_local_qa_memory, local_qa_temp_root, runtime_snapshot_source,
};
use aws_lc_rs::{
    encoding::{AsDer, Pkcs8V1Der},
    rsa::{KeyPair, KeySize},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use luminovia_backend::hex::random_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use tokio::sync::watch;
use zeroize::Zeroizing;

const CHECK_TIMEOUT: Duration = Duration::from_secs(360);
const RSA_PKCS8_ALG_ID: &[u8] = &[
    0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
];

fn tool_bin(root: &Path, name: &str) -> PathBuf {
    #[cfg(windows)]
    let path = root.join("node_modules/.bin").join(format!("{name}.cmd"));
    #[cfg(not(windows))]
    let path = root.join("node_modules/.bin").join(name);
    if path.exists() {
        path
    } else {
        PathBuf::from(name)
    }
}

fn read_der_tlv(input: &[u8], expected_tag: u8) -> Result<(&[u8], &[u8]), String> {
    let (&tag, rest) = input
        .split_first()
        .ok_or_else(|| "truncated DER tag".to_owned())?;
    if tag != expected_tag {
        return Err(format!(
            "unexpected DER tag: expected 0x{expected_tag:02x}, got 0x{tag:02x}"
        ));
    }
    let (&first_len, rest) = rest
        .split_first()
        .ok_or_else(|| "truncated DER length".to_owned())?;
    let (len, rest) = if first_len < 0x80 {
        (usize::from(first_len), rest)
    } else {
        let len_bytes = usize::from(first_len & 0x7f);
        if len_bytes == 0 || len_bytes > 4 {
            return Err("invalid DER length encoding".to_owned());
        }
        let (octets, rest) = rest
            .split_at_checked(len_bytes)
            .ok_or_else(|| "truncated DER length bytes".to_owned())?;
        if octets.first() == Some(&0) {
            return Err("non-minimal DER length encoding".to_owned());
        }
        let raw_len = octets
            .iter()
            .fold(0u32, |acc, &b| (acc << 8) | u32::from(b));
        let len = usize::try_from(raw_len).map_err(|_| "DER length overflow".to_owned())?;
        if len < 0x80 {
            return Err("non-minimal DER length encoding".to_owned());
        }
        (len, rest)
    };
    rest.split_at_checked(len)
        .ok_or_else(|| "truncated DER value".to_owned())
}

fn read_der_uint(input: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (value, rest) = read_der_tlv(input, 0x02)?;
    let (&first, tail) = value
        .split_first()
        .ok_or_else(|| "empty DER integer".to_owned())?;
    if first & 0x80 != 0 {
        return Err("negative DER integer".to_owned());
    }
    if first == 0 {
        let Some(&next) = tail.first() else {
            return Ok((value, rest));
        };
        if next & 0x80 == 0 {
            return Err("non-minimal DER integer".to_owned());
        }
        return Ok((tail, rest));
    }
    Ok((value, rest))
}

fn pkcs8_rsa_jwk_components(pkcs8: &[u8]) -> Result<[Zeroizing<String>; 8], String> {
    let (outer, trailing) = read_der_tlv(pkcs8, 0x30)?;
    if !trailing.is_empty() {
        return Err("trailing bytes in PKCS#8 PrivateKeyInfo".to_owned());
    }
    let (version, rest) = read_der_uint(outer)?;
    if version != [0] {
        return Err("unsupported PKCS#8 version".to_owned());
    }
    let (alg_id, rest) = read_der_tlv(rest, 0x30)?;
    if alg_id != RSA_PKCS8_ALG_ID {
        return Err("unexpected PKCS#8 algorithm identifier".to_owned());
    }
    let (private_key_octet, rest) = read_der_tlv(rest, 0x04)?;
    if !rest.is_empty() {
        return Err("unexpected trailing field in PKCS#8 PrivateKeyInfo".to_owned());
    }
    let (rsa_seq, trailing) = read_der_tlv(private_key_octet, 0x30)?;
    if !trailing.is_empty() {
        return Err("trailing bytes in RSAPrivateKey".to_owned());
    }
    let (rsa_ver, mut rest) = read_der_uint(rsa_seq)?;
    if rsa_ver != [0] {
        return Err("unsupported RSAPrivateKey version".to_owned());
    }
    let mut out = std::array::from_fn(|_| Zeroizing::new(String::new()));
    for slot in &mut out {
        let (int_bytes, next) = read_der_uint(rest)?;
        if int_bytes.first() == Some(&0) {
            return Err("zero RSA private key component".to_owned());
        }
        *slot = Zeroizing::new(URL_SAFE_NO_PAD.encode(int_bytes));
        rest = next;
    }
    if !rest.is_empty() {
        return Err("unexpected trailing field in RSAPrivateKey".to_owned());
    }
    Ok(out)
}

/// Generates a synthetic 2048-bit RSA private JWK for the isolated LTI browser check.
pub fn generate_lti_rsa_jwk() -> Result<Value, String> {
    let key = KeyPair::generate(KeySize::Rsa2048)
        .map_err(|e| format!("failed to generate RSA key: {e}"))?;
    let pkcs8 =
        AsDer::<Pkcs8V1Der>::as_der(&key).map_err(|e| format!("failed to encode RSA key: {e}"))?;
    let [n, e, d, p, q, dp, dq, qi] = pkcs8_rsa_jwk_components(pkcs8.as_ref())?;
    Ok(json!({
        "kty": "RSA",
        "kid": "lti-local-browser-fixture",
        "n": n.as_str(),
        "e": e.as_str(),
        "d": d.as_str(),
        "p": p.as_str(),
        "q": q.as_str(),
        "dp": dp.as_str(),
        "dq": dq.as_str(),
        "qi": qi.as_str(),
    }))
}

pub fn rewrite_lti_supabase_config(
    raw: &str,
    project: &str,
    browser_port: u16,
) -> Result<String, String> {
    let mut out = Vec::new();
    let mut replaced_project = false;
    for line in raw
        .replace(":5173", &format!(":{browser_port}"))
        .split('\n')
    {
        if !replaced_project
            && let Some(after) = line.strip_prefix("project_id")
            && after.trim_start().starts_with('=')
        {
            out.push(format!("project_id = \"{project}\""));
            replaced_project = true;
            continue;
        }
        out.push(line.to_owned());
    }
    allocate_test_service_ports(&out.join("\n")).map_err(|e| e.to_string())
}

/// CLI entrypoint for `--lti-browser-check`.
pub async fn run_lti_browser_check(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("Usage: luminovia-ops --lti-browser-check");
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --lti-browser-check");
        return ExitCode::FAILURE;
    }
    match run_lti_browser_check_impl().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn run_lti_browser_check_impl() -> Result<(), String> {
    assert_local_qa_memory(3)?;
    let docker = assert_local_docker(false)?;
    let root = std::env::current_dir().map_err(|e| format!("cwd error: {e}"))?;
    let run_id = random_hex(4).map_err(|e| format!("random id error: {e}"))?;
    let project = format!("luminovia-portal-test-{run_id}");
    let temp_root = local_qa_temp_root()?;
    let fixture = tempfile::Builder::new()
        .prefix("luminovia-lti-browser-")
        .tempdir_in(&temp_root)
        .map_err(|e| format!("failed to create LTI temp dir: {e}"))?;
    let cwd = fixture.path().join("source");

    let mut env: BTreeMap<String, String> = clean_environment().into_iter().collect();
    env.insert("DOCKER_HOST".into(), docker);
    env.insert("PORTAL_TEST_MODE".into(), "1".into());
    env.remove("DOCKER_CONTEXT");

    let (cancel_tx, cancel_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = cancel_tx.send(true);
    });

    let ops_exe = std::env::current_exe().map_err(|e| format!("current_exe error: {e}"))?;
    let mut started = false;
    let mut failure: Option<String> = None;

    let body_res: Result<(), String> = async {
        copy_dir_filtered(&root, &cwd, &|p| runtime_snapshot_source(p, &root))?;
        link_node_modules(&root.join("node_modules"), &cwd.join("node_modules"))?;
        if root.join("frontend/node_modules").exists() {
            link_node_modules(
                &root.join("frontend/node_modules"),
                &cwd.join("frontend/node_modules"),
            )?;
        }

        let reserved = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("failed to reserve browser port: {e}"))?;
        let browser_port = reserved
            .local_addr()
            .map_err(|e| format!("failed to read reserved browser port: {e}"))?
            .port();
        let config_path = cwd.join("supabase/config.toml");
        let raw_cfg = fs::read_to_string(&config_path)
            .map_err(|e| format!("failed to read {}: {e}", config_path.display()))?;
        let rewritten = rewrite_lti_supabase_config(&raw_cfg, &project, browser_port)?;
        fs::write(&config_path, rewritten)
            .map_err(|e| format!("failed to write {}: {e}", config_path.display()))?;
        drop(reserved);

        let lti_key = generate_lti_rsa_jwk()?;
        let priv_dir = cwd.join(".local");
        private_directory(&priv_dir)?;
        private_write(
            &priv_dir.join("lti.env"),
            &format!(
                "LTI_PLATFORM_ISSUER=https://lti-fixture-portal.example.invalid\nLTI_PLATFORM_RSA_PRIVATE_JWK={lti_key}\n"
            ),
        )?;

        started = true;
        run_command(
            &ops_exe,
            &["--portal".into(), "start".into()],
            &cwd,
            &env,
            CHECK_TIMEOUT,
            false,
            Some(cancel_rx.clone()),
        )
        .await?;

        let mut seed_env = env.clone();
        seed_env.insert("PORTAL_DB_CONTAINER".into(), format!("supabase_db_{project}"));
        run_command(
            &ops_exe,
            &["--local-seed".into()],
            &cwd,
            &seed_env,
            CHECK_TIMEOUT,
            false,
            Some(cancel_rx.clone()),
        )
        .await?;

        let mut pw_env = env.clone();
        pw_env.insert("PORTAL_LTI_BROWSER_FIXTURE".into(), "1".into());
        pw_env.insert(
            "E2E_BASE_URL".into(),
            format!("http://127.0.0.1:{browser_port}"),
        );
        run_command(
            &frontend_tool_bin(&cwd, "playwright"),
            &[
                "test".into(),
                "e2e/integrations.spec.ts".into(),
                "--project".into(),
                "light-1440".into(),
            ],
            &cwd.join("frontend"),
            &pw_env,
            CHECK_TIMEOUT,
            false,
            Some(cancel_rx.clone()),
        )
        .await?;
        Ok(())
    }
    .await;

    if let Err(err) = body_res {
        failure = Some(err);
    }

    if started {
        let stop_res = run_command(
            &ops_exe,
            &["--portal".into(), "stop".into()],
            &cwd,
            &env,
            CHECK_TIMEOUT,
            false,
            None,
        )
        .await;
        if let Err(e) = stop_res {
            failure.get_or_insert(e);
        }
        if let Err(e) = run_command(
            &tool_bin(&root, "supabase"),
            &[
                "stop".into(),
                "--project-id".into(),
                project.clone(),
                "--no-backup".into(),
            ],
            &cwd,
            &env,
            CHECK_TIMEOUT,
            false,
            None,
        )
        .await
        {
            eprintln!("Unable to remove the isolated LTI fixture project: {project}");
            failure.get_or_insert(e);
        }
    }

    drop(fixture);
    if let Some(err) = failure {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_lti_rsa_2048_jwk() {
        let jwk = generate_lti_rsa_jwk().unwrap();
        assert_eq!(jwk["kty"], "RSA");
        assert_eq!(jwk["kid"], "lti-local-browser-fixture");
        for field in ["n", "e", "d", "p", "q", "dp", "dq", "qi"] {
            assert!(
                jwk[field].as_str().is_some_and(|s| !s.is_empty()),
                "missing {field}"
            );
        }
    }

    #[test]
    fn rewrites_lti_config_with_ephemeral_ports() {
        let raw = "project_id = \"luminovia-portal\"\n[api]\nport = 54321\n[auth]\nsite_url = \"http://127.0.0.1:5173\"\n";
        let out =
            rewrite_lti_supabase_config(raw, "luminovia-portal-test-aabbccdd", 59999).unwrap();
        assert!(out.contains("luminovia-portal-test-aabbccdd"));
        assert!(out.contains("http://127.0.0.1:59999"));
        assert!(!out.contains("port = 54321"));
    }
}
