use super::*;
use std::io::Write;
use std::path::Path;
use std::process::{Command as Child, Stdio};

// Same signed domain, canonical encoding and key type as academy-licence.mjs.
// The operator supplies the trust anchor independently of the signed request.
// The fixed verifier never inherits libpq settings, passwords or NODE_OPTIONS.
const VERIFY: &str = r#"
const {createPublicKey,verify}=require('node:crypto');
const {anchor,envelopes}=JSON.parse(require('node:fs').readFileSync(0,'utf8'));
const key=createPublicKey(anchor);
if(key.asymmetricKeyType!=='ed25519')process.exit(1);
const result=envelopes.map(value=>{
  if(!/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/.test(value))process.exit(1);
  const [message,encoded]=value.split('.');
  const data=Buffer.from(message,'base64url'),signature=Buffer.from(encoded,'base64url');
  if(data.toString('base64url')!==message||signature.toString('base64url')!==encoded||
     !verify(null,Buffer.from('Luminovia Academy Licence v1\n'+message),key,signature))process.exit(1);
  return new TextDecoder('utf-8',{fatal:true}).decode(data);
});
process.stdout.write(JSON.stringify(result));
"#;
fn verify(cmd: &Command) -> Result<Vec<String>> {
    let node = std::env::var("PORTAL_ACADEMY_NODE")?;
    let anchor = std::env::var("PORTAL_ACADEMY_VERIFY_KEY")?;
    require(
        Path::new(&node).is_absolute()
            && anchor.len() <= 4096
            && anchor.starts_with("-----BEGIN PUBLIC KEY-----"),
    )?;
    let envelopes = std::iter::once(&cmd.envelope)
        .chain(cmd.previous_envelope.iter())
        .collect::<Vec<_>>();
    require(envelopes.iter().all(|v| v.len() <= 16384))?;
    let mut child = Child::new(node)
        .current_dir("/")
        .env_clear()
        .args(["-e", VERIFY])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let write = child
        .stdin
        .take()
        .ok_or("stdin")?
        .write_all(&serde_json::to_vec(
            &json!({"anchor":anchor,"envelopes":envelopes}),
        )?);
    let result = child.wait_with_output()?;
    write?;
    require(result.status.success() && result.stdout.len() <= 65536)?;
    let raw: Vec<String> = serde_json::from_slice(&result.stdout)?;
    require(raw.len() == envelopes.len())?;
    Ok(raw)
}
fn moment(s: &str) -> Result<OffsetDateTime> {
    require(
        s.len() == 24
            && s.as_bytes()[10] == b'T'
            && s.as_bytes()[17] != b'6'
            && s.as_bytes()[19] == b'.'
            && s.ends_with('Z')
            && !s.starts_with("0000"),
    )?;
    Ok(OffsetDateTime::parse(s, &Rfc3339)?)
}
fn terms(cmd: &Command, raw: &str) -> Result<Terms> {
    require(raw.trim_start().starts_with('{'))?;
    // Require nested objects too; serde struct deserializers also accept arrays.
    let value: Value = serde_json::from_str(raw)?;
    require(value["limits"].is_object())?;
    let t: Terms = serde_json::from_str(raw)?;
    let id = t
        .installation_id
        .parse::<luminovia_backend::identifiers::UserId>()?;
    require(
        t.installation_id == id.to_string()
            && t.installation_id == cmd.installation_id
            && t.edition == cmd.edition
            && t.release_commit == cmd.release_commit,
    )?;
    require(
        matches!(
            t.edition.as_str(),
            "customer-managed" | "customer-self-hosted"
        ) && matches!(t.modules[0].as_str(), "lms" | "lms-standard"),
    )?;
    require(
        t.release_commit.len() == 40
            && t.release_commit
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
    )?;
    for limit in [
        t.limits.seat_count,
        t.limits.storage_bytes,
        t.limits.api_requests_per_minute,
    ] {
        require((1..=9_007_199_254_740_991).contains(&limit))?;
    }
    let issued = moment(&t.issued_at)?;
    let starts = moment(&t.starts_at)?;
    let expires = moment(&t.expires_at)?;
    let grace = moment(&t.grace_until)?;
    require(
        issued <= starts
            && starts < expires
            && expires <= grace
            && grace - expires <= time::Duration::days(30),
    )?;
    Ok(t)
}
pub(super) fn signed(cmd: &Command) -> Result<(Terms, String, Option<String>)> {
    require(match cmd.action.as_str() {
        "status" | "exact_status" | "inventory" => {
            cmd.enabled.is_none()
                && cmd.first_administrator.is_none()
                && cmd.brand.is_none()
                && cmd.previous_envelope.is_none()
        }
        "prepare" => cmd.previous_envelope.is_none() && cmd.enabled.is_none(),
        "access" => {
            cmd.previous_envelope.is_none()
                && cmd.first_administrator.is_none()
                && cmd.enabled.is_some()
                && (cmd.brand.is_none() || cmd.enabled == Some(true))
        }
        "renew" | "renew_check" => {
            cmd.previous_envelope.is_some()
                && cmd.enabled.is_none()
                && cmd.first_administrator.is_none()
                && cmd.brand.is_none()
        }
        _ => false,
    })?;
    let mut raw = verify(cmd)?.into_iter();
    let current = raw.next().ok_or("licence")?;
    let t = terms(cmd, &current)?;
    let previous = raw.next();
    if let Some(old) = previous.as_deref() {
        require(terms(cmd, old)?.issued_at < t.issued_at)?;
    }
    Ok((t, current, previous))
}
