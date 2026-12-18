//! Academy licensing (Ed25519 signing/verification) and disposable installation
//! SQL fixtures mirroring `scripts/academy-licence.mjs`,
//! `scripts/testing/academy-installation.mjs`, and
//! `scripts/testing/academy-migrations.mjs`.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{
    Signature, Signer, SigningKey, VerifyingKey,
    pkcs8::{
        DecodePrivateKey, DecodePublicKey, EncodePrivateKey, EncodePublicKey,
        spki::der::pem::LineEnding,
    },
};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::{Duration as TimeDuration, OffsetDateTime, format_description::well_known::Rfc3339};

use super::db::{TestDatabase, quote_sql};
use super::util::{QaError, migration_map, sha256_hex};

const LICENCE_DOMAIN: &str = "Luminovia Academy Licence v1\n";
const MAX_WIRE_BYTES: usize = 12_222;
const MAX_ENVELOPE_LEN: usize = 16_384;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Signed Academy licence quota limits. Field order matches v1 wire JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcademyLimits {
    pub seat_count: i64,
    pub storage_bytes: i64,
    pub api_requests_per_minute: i64,
}

/// Signed Academy licence payload. Field order matches v1 wire JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AcademyTerms {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
    pub issued_at: String,
    pub starts_at: String,
    pub expires_at: String,
    pub grace_until: String,
    pub modules: [String; 1],
    pub limits: AcademyLimits,
}

/// Out-of-band target identity expected by licence verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyExpected {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
}

impl From<&AcademyTerms> for AcademyExpected {
    fn from(terms: &AcademyTerms) -> Self {
        Self {
            installation_id: terms.installation_id.clone(),
            edition: terms.edition.clone(),
            release_commit: terms.release_commit.clone(),
        }
    }
}

/// Optional PDF release brand pinned during installation preparation/access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyBrand {
    pub name: String,
    pub short_name: String,
    pub theme_color: String,
}

/// Ephemeral or PEM-loaded Ed25519 signing/verifying keypair for Academy tests.
#[derive(Clone)]
pub struct AcademyKeyPair {
    pub signing_key: SigningKey,
    pub verifying_key: VerifyingKey,
}

impl AcademyKeyPair {
    /// Generates a fresh Ed25519 keypair using the OS CSPRNG.
    pub fn generate() -> Result<Self, QaError> {
        let mut secret = [0_u8; 32];
        getrandom::fill(&mut secret)
            .map_err(|err| QaError::new(format!("academy_licence_key: {err}")))?;
        let signing_key = SigningKey::from_bytes(&secret);
        let verifying_key = signing_key.verifying_key();
        Ok(Self {
            signing_key,
            verifying_key,
        })
    }

    pub fn from_private_pem(pem: &str) -> Result<Self, QaError> {
        let signing_key =
            SigningKey::from_pkcs8_pem(pem).map_err(|_| QaError::new("academy_licence_key"))?;
        let verifying_key = signing_key.verifying_key();
        Ok(Self {
            signing_key,
            verifying_key,
        })
    }

    pub fn public_key_pem(&self) -> Result<String, QaError> {
        self.verifying_key
            .to_public_key_pem(LineEnding::LF)
            .map_err(|_| QaError::new("academy_licence_key"))
    }

    pub fn private_key_pem(&self) -> Result<String, QaError> {
        self.signing_key
            .to_pkcs8_pem(LineEnding::LF)
            .map(|z| z.to_string())
            .map_err(|_| QaError::new("academy_licence_key"))
    }
}

pub fn verifying_key_from_pem(pem: &str) -> Result<VerifyingKey, QaError> {
    VerifyingKey::from_public_key_pem(pem).map_err(|_| QaError::new("academy_licence_key"))
}

fn parse_canonical_utc_moment(s: &str) -> Result<OffsetDateTime, QaError> {
    let bytes = s.as_bytes();
    let valid = bytes.len() == 24
        && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22]
            .into_iter()
            .all(|idx| bytes[idx].is_ascii_digit())
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[17] < b'6'
        && bytes[19] == b'.'
        && bytes[23] == b'Z'
        && !s.starts_with("0000");
    if !valid {
        return Err(QaError::new("academy_licence_terms"));
    }
    OffsetDateTime::parse(s, &Rfc3339).map_err(|_| QaError::new("academy_licence_terms"))
}

fn licence_window_state(
    starts: OffsetDateTime,
    expires: OffsetDateTime,
    grace: OffsetDateTime,
    observed: OffsetDateTime,
) -> Result<&'static str, QaError> {
    if !(starts < expires && expires <= grace) {
        return Err(QaError::new("academy_licence_terms"));
    }
    Ok(if observed < starts {
        "scheduled"
    } else if observed < expires {
        "active"
    } else if observed < grace {
        "grace"
    } else {
        "expired"
    })
}

/// Validates Academy licence terms and returns `[starts_ms, expires_ms, grace_ms]`,
/// matching `validateAcademyLicenceTerms` in `scripts/academy-licence.mjs`.
pub fn validate_academy_licence_terms(terms: &AcademyTerms) -> Result<[i64; 3], QaError> {
    if !is_uuid_lower(&terms.installation_id) {
        return Err(QaError::new("academy_licence_terms"));
    }
    if !matches!(
        terms.edition.as_str(),
        "customer-managed" | "customer-self-hosted"
    ) || !matches!(terms.modules[0].as_str(), "lms" | "lms-standard")
    {
        return Err(QaError::new("academy_licence_terms"));
    }
    if !is_lower_hex(&terms.release_commit, 40) {
        return Err(QaError::new("academy_licence_terms"));
    }
    for limit in [
        terms.limits.seat_count,
        terms.limits.storage_bytes,
        terms.limits.api_requests_per_minute,
    ] {
        if !(1..=MAX_SAFE_INTEGER).contains(&limit) {
            return Err(QaError::new("academy_licence_terms"));
        }
    }
    let issued = parse_canonical_utc_moment(&terms.issued_at)?;
    let starts = parse_canonical_utc_moment(&terms.starts_at)?;
    let expires = parse_canonical_utc_moment(&terms.expires_at)?;
    let grace = parse_canonical_utc_moment(&terms.grace_until)?;
    if !(issued <= starts
        && starts < expires
        && expires <= grace
        && grace - expires <= TimeDuration::days(30))
    {
        return Err(QaError::new("academy_licence_terms"));
    }
    let to_ms = |dt: OffsetDateTime| (dt.unix_timestamp_nanos() / 1_000_000) as i64;
    Ok([to_ms(starts), to_ms(expires), to_ms(grace)])
}

/// Signs `terms` with an Ed25519 signing key, producing `<b64url_terms>.<b64url_sig>`,
/// matching `signAcademyLicence` in `scripts/academy-licence.mjs`.
pub fn sign_academy_licence(
    terms: &AcademyTerms,
    private_key: &SigningKey,
) -> Result<String, QaError> {
    let wire = serde_json::to_string(terms)?;
    if wire.len() > MAX_WIRE_BYTES {
        return Err(QaError::new("academy_licence_terms"));
    }
    validate_academy_licence_terms(terms)?;
    let message = URL_SAFE_NO_PAD.encode(wire.as_bytes());
    let payload = format!("{LICENCE_DOMAIN}{message}");
    let sig = private_key.sign(payload.as_bytes());
    Ok(format!(
        "{message}.{}",
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    ))
}

/// Verified offline Academy licence result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcademyLicenceVerified {
    pub state: String,
    pub terms: AcademyTerms,
}

/// Verified offline Academy renewal result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcademyLicenceRenewalVerified {
    pub previous: AcademyTerms,
    pub state: String,
    pub terms: AcademyTerms,
}

fn current_epoch_ms() -> i64 {
    (jiff::Timestamp::now().as_nanosecond() / 1_000_000) as i64
}

/// Formats an epoch-millisecond timestamp as canonical 24-byte `YYYY-MM-DDTHH:MM:SS.mmmZ`.
pub fn format_utc_millis(epoch_ms: i64) -> Result<String, QaError> {
    let ts = jiff::Timestamp::from_millisecond(epoch_ms)
        .map_err(|err| QaError::new(format!("Invalid timestamp ms: {err}")))?;
    let dt = jiff::tz::TimeZone::UTC.to_datetime(ts);
    let ms = dt.subsec_nanosecond() / 1_000_000;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        ms
    ))
}

/// Returns current epoch milliseconds, useful as `now` in Academy fixture tests.
pub fn now_ms() -> i64 {
    current_epoch_ms()
}

fn decode_and_verify_envelope(
    envelope: &str,
    public_key: &VerifyingKey,
    expected: &AcademyExpected,
) -> Result<AcademyTerms, QaError> {
    if envelope.len() > MAX_ENVELOPE_LEN {
        return Err(QaError::new("academy_licence_encoding"));
    }
    let Some((message, encoded)) = envelope.split_once('.') else {
        return Err(QaError::new("academy_licence_encoding"));
    };
    let is_b64url = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !is_b64url(message) || encoded.len() != 86 || !is_b64url(encoded) {
        return Err(QaError::new("academy_licence_encoding"));
    }
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| QaError::new("academy_licence_rejected"))?;
    let signature =
        Signature::from_slice(&sig_bytes).map_err(|_| QaError::new("academy_licence_rejected"))?;
    public_key
        .verify_strict(format!("{LICENCE_DOMAIN}{message}").as_bytes(), &signature)
        .map_err(|_| QaError::new("academy_licence_rejected"))?;

    let raw_bytes = URL_SAFE_NO_PAD
        .decode(message)
        .map_err(|_| QaError::new("academy_licence_rejected"))?;
    let raw = String::from_utf8(raw_bytes).map_err(|_| QaError::new("academy_licence_rejected"))?;
    if !raw.trim_start().starts_with('{') {
        return Err(QaError::new("academy_licence_rejected"));
    }
    let shape: Value =
        serde_json::from_str(&raw).map_err(|_| QaError::new("academy_licence_rejected"))?;
    if !shape["limits"].is_object() {
        return Err(QaError::new("academy_licence_rejected"));
    }
    let terms: AcademyTerms =
        serde_json::from_str(&raw).map_err(|_| QaError::new("academy_licence_rejected"))?;
    if terms.installation_id != expected.installation_id
        || terms.edition != expected.edition
        || terms.release_commit != expected.release_commit
    {
        return Err(QaError::new("academy_licence_binding"));
    }
    validate_academy_licence_terms(&terms)?;
    Ok(terms)
}

fn validate_expected(expected: &AcademyExpected) -> Result<(), QaError> {
    if !is_uuid_lower(&expected.installation_id)
        || !matches!(
            expected.edition.as_str(),
            "customer-self-hosted" | "customer-managed"
        )
        || !is_lower_hex(&expected.release_commit, 40)
    {
        return Err(QaError::new("academy_licence_binding"));
    }
    Ok(())
}

/// Verifies canonical encoding, Ed25519 signature, signed terms, and installation
/// binding, matching `verifyAcademyLicence` in `scripts/academy-licence.mjs`.
pub fn verify_academy_licence(
    envelope: &str,
    public_key: &VerifyingKey,
    expected: &AcademyExpected,
    observed_ms: Option<i64>,
) -> Result<AcademyLicenceVerified, QaError> {
    validate_expected(expected)?;
    let terms = decode_and_verify_envelope(envelope, public_key, expected)?;
    let ms = observed_ms.unwrap_or_else(current_epoch_ms);
    let observed = OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map_err(|_| QaError::new("academy_licence_binding"))?;
    let starts = parse_canonical_utc_moment(&terms.starts_at)?;
    let expires = parse_canonical_utc_moment(&terms.expires_at)?;
    let grace = parse_canonical_utc_moment(&terms.grace_until)?;
    let state = match licence_window_state(starts, expires, grace, observed)? {
        "scheduled" => "not-yet-valid",
        other => other,
    };
    Ok(AcademyLicenceVerified {
        state: state.to_owned(),
        terms,
    })
}

/// Verifies a renewal pair of signed Academy envelopes under the same operator
/// trust and release binding, matching `verifyAcademyLicenceRenewal`.
pub fn verify_academy_licence_renewal(
    previous_envelope: &str,
    envelope: &str,
    public_key: &VerifyingKey,
    expected: &AcademyExpected,
    observed_ms: Option<i64>,
) -> Result<AcademyLicenceRenewalVerified, QaError> {
    validate_expected(expected)?;
    let current = verify_academy_licence(envelope, public_key, expected, observed_ms)?;
    if current.state == "not-yet-valid" {
        return Err(QaError::new("academy_install_renewal_inactive"));
    }
    let previous = decode_and_verify_envelope(previous_envelope, public_key, expected)?;
    if previous.issued_at >= current.terms.issued_at {
        return Err(QaError::new("academy_install_renewal_issue_time"));
    }
    Ok(AcademyLicenceRenewalVerified {
        previous,
        state: current.state,
        terms: current.terms,
    })
}

fn validate_brand_text(value: &str, max_utf16: usize) -> Result<(), QaError> {
    let len_utf16 = value.encode_utf16().count();
    if !(1..=max_utf16).contains(&len_utf16) {
        return Err(QaError::new("academy_brand_invalid"));
    }
    if value.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '<' | '>'
                    | '\u{ad}'
                    | '\u{61c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
            )
    }) {
        return Err(QaError::new("academy_brand_invalid"));
    }
    Ok(())
}

fn validate_brand(brand: &AcademyBrand) -> Result<(), QaError> {
    validate_brand_text(&brand.name, 72)?;
    validate_brand_text(&brand.short_name, 20)?;
    let color = brand.theme_color.as_bytes();
    if color.len() != 7 || color[0] != b'#' || !color[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        return Err(QaError::new("academy_brand_invalid"));
    }
    Ok(())
}

fn pin_pdf_brand_sql(
    terms: &AcademyTerms,
    brand: Option<&AcademyBrand>,
) -> Result<String, QaError> {
    let Some(b) = brand else {
        return Ok(String::new());
    };
    validate_brand(b)?;
    Ok(format!(
        "select private.pin_academy_pdf_release_brand({}::uuid, {}, {}, {}, {});",
        quote_sql(&terms.installation_id),
        quote_sql(&terms.release_commit),
        quote_sql(&b.name),
        quote_sql(&b.short_name),
        quote_sql(&b.theme_color),
    ))
}

/// Migration ledger summary reported by [`read_academy_installation_status`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationLedgerReceipt {
    pub count: usize,
    pub last_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// Quota usage summary reported when `operational_inventory` is true.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaUsageReceipt {
    pub occupied_seats: u64,
    pub used_storage_bytes: u64,
}

/// Status snapshot returned by [`read_academy_installation_status`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyInstallationStatus {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
    pub licence_status: String,
    pub licence_expires_at: String,
    pub licence_grace_until: String,
    pub course_access_status: Option<String>,
    pub migration_ledger: Option<MigrationLedgerReceipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_usage: Option<QuotaUsageReceipt>,
}

/// Options for [`read_academy_installation_status`].
#[derive(Clone)]
pub struct AcademyStatusOptions {
    pub envelope: String,
    pub public_key: VerifyingKey,
    pub expected: AcademyExpected,
    pub now_ms: Option<i64>,
    pub require_exact_licence: bool,
    pub operational_inventory: bool,
}

/// Validates an installation receipt against expected target identity, mirroring
/// `cleanReceipt` in `scripts/academy-installation.mjs`.
pub fn clean_receipt(
    receipt: &AcademyInstallationStatus,
    target: &AcademyExpected,
    operational: bool,
) -> Result<(), QaError> {
    if receipt.installation_id != target.installation_id
        || receipt.edition != target.edition
        || receipt.release_commit != target.release_commit
    {
        return Err(QaError::new("academy_status_target_mismatch"));
    }
    if !matches!(
        receipt.licence_status.as_str(),
        "active" | "grace" | "expired" | "scheduled"
    ) {
        return Err(QaError::new("academy_status_target_mismatch"));
    }
    if let Some(ref access_status) = receipt.course_access_status
        && access_status != &receipt.licence_status
    {
        return Err(QaError::new("academy_status_target_mismatch"));
    }
    if let Some(ref ledger) = receipt.migration_ledger {
        if let Some(ref last) = ledger.last_version
            && (last.len() != 14 || !last.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(QaError::new("academy_status_target_mismatch"));
        }
        if operational
            && let Some(ref digest) = ledger.sha256
            && !is_lower_hex(digest, 64)
        {
            return Err(QaError::new("academy_status_target_mismatch"));
        }
    }
    if operational && receipt.quota_usage.is_none() {
        return Err(QaError::new("academy_status_target_mismatch"));
    }
    Ok(())
}

fn parse_pg_timestamptz(raw: &str) -> Result<OffsetDateTime, QaError> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|_| QaError::new("academy_status_target_mismatch"))
}

/// Reads an Academy installation's release, licence, migration ledger, and
/// optional operational quota inventory from `db`, mirroring
/// `readAcademyInstallationStatus`.
pub async fn read_academy_installation_status(
    db: &TestDatabase,
    opts: &AcademyStatusOptions,
) -> Result<AcademyInstallationStatus, QaError> {
    let verified = verify_academy_licence(
        &opts.envelope,
        &opts.public_key,
        &opts.expected,
        opts.now_ms,
    )?;
    let terms = &verified.terms;
    let exact_clause = if opts.require_exact_licence {
        let wire = serde_json::to_string(terms)?;
        format!(" and licence.terms = {}::jsonb", quote_sql(&wire))
    } else {
        String::new()
    };
    let licence_sql = format!(
        "select jsonb_build_object(\
           'installation_id', identity.installation_id,\
           'edition', identity.edition,\
           'release_commit', licence.terms->>'release_commit',\
           'database_time', pg_catalog.statement_timestamp(),\
           'licence_starts_at', licence.starts_at,\
           'licence_expires_at', licence.expires_at,\
           'licence_grace_until', licence.grace_until,\
           'access_release', access.release_commit\
         )\
         from private.installation_identity identity\
         join private.installation_verified_licence licence on licence.installation_id = identity.installation_id\
         left join private.academy_course_access access on access.installation_id = identity.installation_id\
         where identity.singleton\
           and identity.installation_id = {}::uuid\
           and identity.edition = {}\
           and licence.terms->>'release_commit' = {}{exact_clause}",
        quote_sql(&terms.installation_id),
        quote_sql(&terms.edition),
        quote_sql(&terms.release_commit),
    );
    let raw = db.sql(&licence_sql).await?;
    if raw.trim().is_empty() {
        return Err(QaError::new("academy_status_target_mismatch"));
    }
    let row: Value = serde_json::from_str(raw.trim())
        .map_err(|_| QaError::new("academy_status_target_mismatch"))?;
    let str_field = |key: &str| -> Result<String, QaError> {
        row.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| QaError::new("academy_status_target_mismatch"))
    };
    let starts_at = parse_pg_timestamptz(&str_field("licence_starts_at")?)?;
    let expires_at_str = str_field("licence_expires_at")?;
    let grace_until_str = str_field("licence_grace_until")?;
    let expires_at = parse_pg_timestamptz(&expires_at_str)?;
    let grace_until = parse_pg_timestamptz(&grace_until_str)?;
    let db_time = parse_pg_timestamptz(&str_field("database_time")?)?;
    let state = licence_window_state(starts_at, expires_at, grace_until, db_time)?;
    let access_release = row.get("access_release").and_then(Value::as_str);
    let course_access_status =
        (access_release == Some(terms.release_commit.as_str())).then(|| state.to_owned());

    let has_ledger = db
        .sql("select pg_catalog.to_regclass('supabase_migrations.schema_migrations') is not null")
        .await?
        .trim()
        == "t";
    let migration_ledger = if !has_ledger {
        None
    } else {
        let ledger_sql = if opts.operational_inventory {
            "select pg_catalog.json_build_array(\
               version,\
               pg_catalog.encode(\
                 pg_catalog.sha256(\
                   pg_catalog.convert_to(\
                     case when pg_catalog.array_lower(statements, 1) <= 1 and pg_catalog.array_upper(statements, 1) >= 1 then statements[1] else null end,\
                     'UTF8'\
                   )\
                 ),\
                 'hex'\
               )\
             ) from supabase_migrations.schema_migrations order by version asc"
        } else {
            "select pg_catalog.json_build_array(version) from supabase_migrations.schema_migrations order by version asc"
        };
        let ledger_raw = db.sql(ledger_sql).await?;
        let mut count = 0_usize;
        let mut last_version = None;
        let mut hasher = Sha256::new();
        let mut first = true;
        for line in ledger_raw.lines().filter(|l| !l.trim().is_empty()) {
            let arr: Value = serde_json::from_str(line)
                .map_err(|_| QaError::new("academy_status_target_mismatch"))?;
            let items = arr
                .as_array()
                .ok_or_else(|| QaError::new("academy_status_target_mismatch"))?;
            let version = items
                .first()
                .and_then(Value::as_str)
                .ok_or_else(|| QaError::new("academy_status_target_mismatch"))?
                .to_owned();
            if opts.operational_inventory {
                let hash = items
                    .get(1)
                    .and_then(Value::as_str)
                    .ok_or_else(|| QaError::new("academy_status_target_mismatch"))?;
                if !first {
                    hasher.update(b"\n");
                }
                first = false;
                hasher.update(version.as_bytes());
                hasher.update(b":");
                hasher.update(hash.as_bytes());
            }
            count += 1;
            last_version = Some(version);
        }
        Some(MigrationLedgerReceipt {
            count,
            last_version,
            sha256: if opts.operational_inventory && count > 0 {
                Some(format!("{:x}", hasher.finalize()))
            } else {
                None
            },
        })
    };

    let quota_usage = if opts.operational_inventory {
        let storage_raw = db
            .sql("select coalesce(sum(size_bytes), 0)::bigint from public.document_versions")
            .await?;
        let used_storage_bytes: u64 = storage_raw
            .trim()
            .parse()
            .map_err(|_| QaError::new("academy_status_target_mismatch"))?;
        let seats_sql = format!(
            "with holders as materialized (\
               select u.id, lower(u.email) as email, u.created_at\
               from auth.users u join public.profiles p on p.id = u.id\
               where p.active and exists (select 1 from public.user_roles r where r.user_id = u.id)\
             ),\
             requests as materialized (\
               select pg_catalog.gen_random_uuid() as token, user_id, email, created_at\
               from private.academy_account_requests\
               where installation_id = {}::uuid and status in ('reserved','cleanup')\
             )\
             select count(*)::bigint from holders\
             union all\
             select coalesce(count(distinct q.token), 0)::bigint\
             from requests q\
             left join holders by_id on by_id.id = q.user_id\
             left join holders by_mail on by_mail.email = q.email\
             where not (case when q.user_id is not null then by_id.id is not null else (by_mail.id is not null and by_mail.created_at >= q.created_at) end)",
            quote_sql(&terms.installation_id)
        );
        let seats_raw = db.sql(&seats_sql).await?;
        let mut occupied_seats = 0_u64;
        for line in seats_raw.lines().filter(|l| !l.trim().is_empty()) {
            occupied_seats += line
                .trim()
                .parse::<u64>()
                .map_err(|_| QaError::new("academy_status_target_mismatch"))?;
        }
        Some(QuotaUsageReceipt {
            occupied_seats,
            used_storage_bytes,
        })
    } else {
        None
    };

    let status = AcademyInstallationStatus {
        installation_id: str_field("installation_id")?,
        edition: str_field("edition")?,
        release_commit: str_field("release_commit")?,
        licence_status: state.to_owned(),
        licence_expires_at: expires_at_str,
        licence_grace_until: grace_until_str,
        course_access_status,
        migration_ledger,
        quota_usage,
    };
    clean_receipt(
        &status,
        &AcademyExpected::from(terms),
        opts.operational_inventory,
    )?;
    Ok(status)
}

/// Options for [`prepare_academy_installation`].
#[derive(Clone)]
pub struct PrepareAcademyOptions {
    pub envelope: String,
    pub public_key: VerifyingKey,
    pub expected: AcademyExpected,
    pub now_ms: Option<i64>,
    pub first_administrator: Option<String>,
    pub release_pdf_brand: Option<AcademyBrand>,
}

/// Receipt returned by [`prepare_academy_installation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreparedAcademyInstallation {
    pub installation_id: String,
    pub edition: String,
    pub licence_status: String,
    pub customer_ready: bool,
    pub lms_available: bool,
    pub marketplace_available: bool,
    pub company_premium_switch_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academy_standard_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_administrator: Option<String>,
}

/// Provisions an Academy installation and applies verified signed terms,
/// mirroring `prepareAcademyInstallation` in `scripts/testing/academy-installation.mjs`.
pub async fn prepare_academy_installation(
    db: &TestDatabase,
    opts: &PrepareAcademyOptions,
) -> Result<PreparedAcademyInstallation, QaError> {
    let verified = verify_academy_licence(
        &opts.envelope,
        &opts.public_key,
        &opts.expected,
        opts.now_ms,
    )?;
    if verified.state != "active" {
        return Err(QaError::new("academy_licence_is_not_active"));
    }
    let admin_id = match opts.first_administrator.as_deref() {
        Some(id) => {
            if !luminovia_backend::identifiers::is_uuid_any_case(id) {
                return Err(QaError::new("academy_first_administrator_id_invalid"));
            }
            Some(id.to_ascii_lowercase())
        }
        None => None,
    };
    let terms = &verified.terms;
    let terms_json = serde_json::to_string(terms)?;
    let brand_sql = pin_pdf_brand_sql(terms, opts.release_pdf_brand.as_ref())?;
    let admin_sql = match admin_id.as_deref() {
        Some(id) => format!(
            " || jsonb_build_object('first_administrator', private.bootstrap_academy_first_administrator({}::uuid, {}, {}::uuid))",
            quote_sql(&terms.installation_id),
            quote_sql(&terms.release_commit),
            quote_sql(id),
        ),
        None => String::new(),
    };
    let stmt = format!(
        "begin;\
         select private.provision_customer_installation({id}::uuid,{ed});\
         select private.apply_verified_installation_licence({tj}::jsonb);\
         {brand_sql}\
         select jsonb_build_object(\
           'installation_id', identity.installation_id,\
           'edition', identity.edition,\
           'release_commit', licence.terms->>'release_commit',\
           'database_time', pg_catalog.statement_timestamp(),\
           'licence_starts_at', licence.starts_at,\
           'licence_expires_at', licence.expires_at,\
           'licence_grace_until', licence.grace_until,\
           'access_release', access.release_commit\
         ){admin_sql}\
         from private.installation_identity identity\
         join private.installation_verified_licence licence on licence.installation_id = identity.installation_id\
         left join private.academy_course_access access on access.installation_id = identity.installation_id\
         where identity.singleton\
           and identity.installation_id = {id}::uuid\
           and identity.edition = {ed}\
           and licence.terms->>'release_commit' = {rel};\
         commit;",
        id = quote_sql(&terms.installation_id),
        ed = quote_sql(&terms.edition),
        tj = quote_sql(&terms_json),
        rel = quote_sql(&terms.release_commit),
    );
    let raw = db.sql(&stmt).await?;
    let row: Value = serde_json::from_str(raw.trim())
        .map_err(|_| QaError::new("academy_installation_confirmation_failed"))?;
    let starts_at = parse_pg_timestamptz(
        row.get("licence_starts_at")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("academy_installation_confirmation_failed"))?,
    )?;
    let expires_at = parse_pg_timestamptz(
        row.get("licence_expires_at")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("academy_installation_confirmation_failed"))?,
    )?;
    let grace_until = parse_pg_timestamptz(
        row.get("licence_grace_until")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("academy_installation_confirmation_failed"))?,
    )?;
    let db_time = parse_pg_timestamptz(
        row.get("database_time")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("academy_installation_confirmation_failed"))?,
    )?;
    let state = licence_window_state(starts_at, expires_at, grace_until, db_time)?;
    let access_release = row.get("access_release").and_then(Value::as_str);
    let release_commit = row.get("release_commit").and_then(Value::as_str);
    let academy_standard_only = (access_release.is_some()
        && access_release == release_commit
        && terms.modules[0] == "lms-standard")
        .then_some(true);
    let out = PreparedAcademyInstallation {
        installation_id: row
            .get("installation_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        edition: row
            .get("edition")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        licence_status: state.to_owned(),
        customer_ready: false,
        lms_available: false,
        marketplace_available: false,
        company_premium_switch_available: false,
        academy_standard_only,
        first_administrator: row
            .get("first_administrator")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    if out.installation_id != terms.installation_id
        || out.edition != terms.edition
        || out.licence_status != "active"
        || (admin_id.is_some() && out.first_administrator != admin_id)
    {
        return Err(QaError::new("academy_installation_confirmation_failed"));
    }
    Ok(out)
}

/// Renews a pinned Academy licence in `db`, mirroring
/// `renewAcademyInstallationLicence` in `scripts/testing/academy-installation.mjs`.
pub async fn renew_academy_installation_licence(
    db: &TestDatabase,
    previous_envelope: &str,
    envelope: &str,
    public_key: &VerifyingKey,
    expected: &AcademyExpected,
    now_ms: Option<i64>,
) -> Result<(), QaError> {
    let verified =
        verify_academy_licence_renewal(previous_envelope, envelope, public_key, expected, now_ms)?;
    let terms = &verified.terms;
    let installation = quote_sql(&terms.installation_id);
    let edition = quote_sql(&terms.edition);
    let new_terms = quote_sql(&serde_json::to_string(terms)?);
    if verified.state != "active" {
        let check = db
            .sql(&format!(
                "begin read only;\
                 select exists (\
                   select 1 from private.installation_identity identity\
                   join private.installation_verified_licence licence using (installation_id)\
                   where identity.installation_id = {installation}::uuid\
                     and identity.edition = {edition}\
                     and licence.terms = {new_terms}::jsonb\
                 );\
                 commit;"
            ))
            .await?;
        if check.trim() != "t" {
            return Err(QaError::new("academy_install_renewal_inactive"));
        }
        return Ok(());
    }
    let previous_terms = quote_sql(&serde_json::to_string(&verified.previous)?);
    let res = db
        .sql(&format!(
            "begin;\
             do $renewal$\
             declare current_terms jsonb;\
             begin\
               perform 1 from private.installation_identity\
               where installation_id = {installation}::uuid and edition = {edition}\
               for update;\
               if not found then\
                 raise exception 'Academy licence renewal target differs' using errcode = '22023';\
               end if;\
               select terms into current_terms from private.installation_verified_licence\
               where installation_id = {installation}::uuid;\
               if current_terms = {new_terms}::jsonb then\
                 return;\
               end if;\
               if current_terms is distinct from {previous_terms}::jsonb then\
                 raise exception 'Academy licence changed concurrently' using errcode = '40001';\
               end if;\
               if clock_timestamp() < {starts}::timestamptz or clock_timestamp() >= {expires}::timestamptz then\
                 raise exception 'Academy licence renewal is inactive' using errcode = '22023';\
               end if;\
               perform private.apply_verified_installation_licence({new_terms}::jsonb);\
             end\
             $renewal$;\
             select coalesce(terms = {new_terms}::jsonb, false)\
             from private.installation_verified_licence\
             where installation_id = {installation}::uuid;\
             commit;",
            starts = quote_sql(&terms.starts_at),
            expires = quote_sql(&terms.expires_at),
        ))
        .await?;
    if res.trim() != "t" {
        return Err(QaError::new("academy_install_renewal_database_receipt"));
    }
    Ok(())
}

/// Options for [`configure_academy_course_access`].
#[derive(Clone)]
pub struct AcademyCourseAccessOptions {
    pub envelope: String,
    pub public_key: VerifyingKey,
    pub expected: AcademyExpected,
    pub now_ms: Option<i64>,
    pub enabled: bool,
    pub release_pdf_brand: Option<AcademyBrand>,
}

/// Receipt returned by [`configure_academy_course_access`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyCourseAccessReceipt {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
    pub enabled: bool,
}

/// Opens or closes the course profile for a prepared, exact licensed release,
/// mirroring `configureAcademyCourseAccess`. An expired signed licence remains
/// sufficient to close its own profile.
pub async fn configure_academy_course_access(
    db: &TestDatabase,
    opts: &AcademyCourseAccessOptions,
) -> Result<AcademyCourseAccessReceipt, QaError> {
    let verified = verify_academy_licence(
        &opts.envelope,
        &opts.public_key,
        &opts.expected,
        opts.now_ms,
    )?;
    if opts.enabled && verified.state != "active" {
        return Err(QaError::new("academy_licence_is_not_active"));
    }
    let terms = &verified.terms;
    let brand_sql = if opts.enabled {
        pin_pdf_brand_sql(terms, opts.release_pdf_brand.as_ref())?
    } else {
        String::new()
    };
    let installation = quote_sql(&terms.installation_id);
    let release = quote_sql(&terms.release_commit);
    let raw = db
        .sql(&format!(
            "begin;\
             {brand_sql}\
             select private.configure_academy_course_access({installation}::uuid, {release}, {enabled})\
             from private.installation_identity\
             where installation_id = {installation}::uuid and edition = {edition};\
             select jsonb_build_object(\
               'installation_id', identity.installation_id,\
               'edition', identity.edition,\
               'access_release', access.release_commit\
             )\
             from private.installation_identity identity\
             left join private.academy_course_access access using (installation_id)\
             where identity.singleton;\
             commit;",
            enabled = opts.enabled,
            edition = quote_sql(&terms.edition),
        ))
        .await?;
    let stored: Value = serde_json::from_str(raw.trim())
        .map_err(|_| QaError::new("academy_course_access_confirmation_failed"))?;
    let access_release = stored.get("access_release").and_then(Value::as_str);
    let current = AcademyCourseAccessReceipt {
        installation_id: stored
            .get("installation_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        edition: stored
            .get("edition")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        release_commit: terms.release_commit.clone(),
        enabled: access_release == Some(terms.release_commit.as_str()),
    };
    if current.installation_id != terms.installation_id
        || current.edition != terms.edition
        || current.enabled != opts.enabled
    {
        return Err(QaError::new("academy_course_access_confirmation_failed"));
    }
    Ok(current)
}

/// Parsed migration entry used by [`load_academy_migrations`] and
/// [`academy_migration_inventory`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcademyMigrationSource {
    pub version: String,
    pub name: String,
    pub source: String,
}

/// Byte-exact ledger aggregate matching `academyMigrationInventory` in
/// `scripts/testing/academy-migrations.mjs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademyMigrationInventory {
    pub count: usize,
    pub last_version: String,
    pub sha256: String,
}

/// Loads all checked-in migrations in canonical Academy format.
pub fn load_academy_migrations() -> Result<Vec<AcademyMigrationSource>, QaError> {
    let map = migration_map()?;
    let mut out = Vec::with_capacity(map.len());
    for (filename, source) in map {
        let stem = filename
            .strip_suffix(".sql")
            .ok_or_else(|| QaError::new("academy_migration_filename"))?;
        let (version, name) = stem
            .split_once('_')
            .ok_or_else(|| QaError::new("academy_migration_filename"))?;
        out.push(AcademyMigrationSource {
            version: version.to_owned(),
            name: name.to_owned(),
            source: source.clone(),
        });
    }
    Ok(out)
}

/// Computes the byte-exact migration inventory digest without exposing SQL.
pub fn academy_migration_inventory(
    migrations: &[AcademyMigrationSource],
) -> Result<AcademyMigrationInventory, QaError> {
    let last_version = migrations
        .last()
        .map(|m| m.version.clone())
        .ok_or_else(|| QaError::new("Empty migration list"))?;
    let entries: Vec<String> = migrations
        .iter()
        .map(|m| format!("{}:{}", m.version, sha256_hex(m.source.as_bytes())))
        .collect();
    let sha256 = sha256_hex(entries.join("\n").as_bytes());
    Ok(AcademyMigrationInventory {
        count: entries.len(),
        last_version,
        sha256,
    })
}

/// Builds a synthetic active licence + Ed25519 keypair fixture for `edition`
/// (`"customer-managed"` or `"customer-self-hosted"`).
pub fn synthetic_academy_fixture(
    edition: &str,
    release_commit: &str,
) -> Result<(AcademyTerms, AcademyKeyPair, String, i64), QaError> {
    let now = current_epoch_ms();
    let day_ms = 86_400_000_i64;
    let terms = AcademyTerms {
        installation_id: super::util::random_uuid(),
        edition: edition.to_owned(),
        release_commit: release_commit.to_owned(),
        issued_at: format_utc_millis(now - 4 * day_ms)?,
        starts_at: format_utc_millis(now - 3 * day_ms)?,
        expires_at: format_utc_millis(now + 2 * day_ms)?,
        grace_until: format_utc_millis(now + 4 * day_ms)?,
        modules: ["lms".to_owned()],
        limits: AcademyLimits {
            seat_count: 10,
            storage_bytes: 100_000,
            api_requests_per_minute: 20,
        },
    };
    let keypair = AcademyKeyPair::generate()?;
    let envelope = sign_academy_licence(&terms, &keypair.signing_key)?;
    Ok((terms, keypair, envelope, now))
}
