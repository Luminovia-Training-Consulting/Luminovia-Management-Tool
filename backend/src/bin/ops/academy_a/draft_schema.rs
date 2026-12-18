//! Canonical wire structs and field validators for Academy customer drafts,
//! licence requests, and handover fulfilment receipts.

use super::AcademyError;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftBranding {
    pub name: String,
    pub short_name: String,
    pub theme: String,
    pub theme_color: String,
    pub approved_assets_reference: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InitialAdministrator {
    pub email: String,
    pub username: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftTarget {
    pub edition: String,
    pub portal_origin: String,
    pub domain_status: String,
    pub runtime_directory: String,
    pub host_reference: String,
    pub data_region: String,
    pub tls: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftPreferences {
    pub locale: String,
    pub time_zone: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftSupport {
    pub agreement_reference: String,
    pub contact_email: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicenceLimits {
    pub seat_count: u64,
    pub storage_bytes: u64,
    pub api_requests_per_minute: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftLicence {
    pub release_commit: String,
    pub limits: LicenceLimits,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_package: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcademyCustomerDraft {
    pub version: u8,
    pub request_id: String,
    pub purpose: String,
    pub legal_customer_name: String,
    pub branding: DraftBranding,
    pub initial_administrator: InitialAdministrator,
    pub target: DraftTarget,
    pub preferences: DraftPreferences,
    pub smtp_mode: String,
    pub backup_retention_days: u64,
    pub support: DraftSupport,
    pub licence: DraftLicence,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftReceipt {
    pub version: u8,
    pub status: String,
    pub installation_id: String,
    pub approval_sha256: String,
    pub approved_at: String,
    pub draft: AcademyCustomerDraft,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicenceRequest {
    pub version: u8,
    pub action_id: String,
    pub draft_request_id: String,
    pub action: String,
    pub preceding_licence_sha256: Option<String>,
    #[serde(default)]
    pub existing_licence_sha256: Option<String>,
    pub agreement_reference: String,
    pub release_commit: String,
    pub limits: LicenceLimits,
    pub issued_at: String,
    pub starts_at: String,
    pub expires_at: String,
    pub grace_until: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lms_package: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicenceReceipt {
    pub request: LicenceRequest,
    pub installation_id: String,
    pub tier: String,
    pub approval_sha256: String,
    pub recorded_at: String,
    pub licence_sha256: String,
    pub envelope: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FulfilmentRequest {
    pub version: u8,
    pub draft_request_id: String,
    pub licence_action_id: String,
    pub agreement_reference: String,
    pub handover_reference: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FulfilmentReceipt {
    pub request: FulfilmentRequest,
    pub handoff_sha256: String,
    pub licence_sha256: String,
    pub approval_sha256: String,
    pub confirmed_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct DraftRegistry {
    pub version: u8,
    pub drafts: Vec<DraftReceipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub licences: Option<Vec<LicenceReceipt>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fulfilments: Option<Vec<FulfilmentReceipt>>,
}

/// Check if two POSIX paths overlap (one is inside or equal to the other).
pub fn academy_paths_overlap(a: &str, b: &str) -> bool {
    let inside = |cand: &str, parent: &str| {
        cand == parent
            || cand
                .strip_prefix(parent)
                .is_some_and(|r| r.starts_with('/'))
    };
    inside(a, b) || inside(b, a)
}

pub fn is_uuid_v4_lower(s: &str) -> bool {
    if !is_uuid_lower(s) {
        return false;
    }
    let b = s.as_bytes();
    b[14] == b'4' && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

pub fn is_valid_reference(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && s.len() <= 120
        && bytes.all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
}

pub fn is_valid_release_commit(s: &str) -> bool {
    is_lower_hex(s, 40) && s.bytes().any(|b| b != b'0')
}

pub fn is_valid_brand_text(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.chars().count() <= max_len
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(c, '<' | '>' | '\u{00ad}' | '\u{061c}' | '\u{feff}')
                || ('\u{200b}'..='\u{200f}').contains(&c)
                || ('\u{202a}'..='\u{202e}').contains(&c)
                || ('\u{2060}'..='\u{206f}').contains(&c)
        })
}

pub fn is_valid_private_label(s: &str, max_len: usize) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > max_len {
        return None;
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '<' | '>' | '\u{00ad}' | '\u{061c}' | '\u{feff}' | '\u{2028}' | '\u{2029}'
            )
            || ('\u{200b}'..='\u{200f}').contains(&c)
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2060}'..='\u{206f}').contains(&c)
    }) {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn is_valid_email(s: &str) -> Option<String> {
    let lower = s.to_ascii_lowercase();
    if lower.len() > 254 || lower.contains(char::is_whitespace) {
        return None;
    }
    let (local, domain) = lower.split_once('@')?;
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || !domain.contains('.')
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
        || !domain.split('.').all(|lbl| {
            !lbl.is_empty() && lbl.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || domain
            .split('.')
            .next_back()
            .is_none_or(|tld| tld.len() < 2 || !tld.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return None;
    }
    Some(lower)
}

pub fn is_valid_domain_labels(host: &str) -> bool {
    let mut count = 0usize;
    let mut last_lbl = "";
    for lbl in host.split('.') {
        count += 1;
        last_lbl = lbl;
        if lbl.is_empty()
            || lbl.len() > 63
            || lbl.starts_with('-')
            || lbl.ends_with('-')
            || !lbl
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return false;
        }
    }
    count >= 2
        && last_lbl
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase())
}

pub fn is_valid_runtime_directory(s: &str) -> bool {
    if s.len() > 240 || !s.starts_with('/') {
        return false;
    }
    let segs: Vec<&str> = s[1..].split('/').collect();
    segs.len() >= 2
        && segs.iter().all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

pub fn is_valid_time_zone(zone: &str) -> bool {
    if zone.is_empty() || zone.len() > 80 {
        return false;
    }
    let mut bytes = zone.bytes();
    if !bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        || !bytes.all(|b| b.is_ascii_alphanumeric() || b"_+/-".contains(&b))
    {
        return false;
    }
    TimeZone::get(zone).is_ok()
}

fn is_utc_ms_iso(s: &str) -> bool {
    s.len() == 24 && s.ends_with('Z') && s.parse::<Timestamp>().is_ok()
}

/// Strictly parse a current licence request (`initial-licensed`, `adopt-licensed`, `renew`).
pub fn parse_licence_request(input: &Value) -> Result<LicenceRequest, AcademyError> {
    let invalid = || {
        AcademyError::new(
            "academy_licence_request_invalid",
            "Invalid private licence request fields or version.",
        )
    };
    let req: LicenceRequest = serde_json::from_value(input.clone()).map_err(|_| invalid())?;
    let obj = input.as_object().ok_or_else(invalid)?;
    for k in obj.keys() {
        if !matches!(
            k.as_str(),
            "version"
                | "action_id"
                | "draft_request_id"
                | "action"
                | "preceding_licence_sha256"
                | "existing_licence_sha256"
                | "agreement_reference"
                | "release_commit"
                | "limits"
                | "issued_at"
                | "starts_at"
                | "expires_at"
                | "grace_until"
                | "lms_package"
        ) {
            return Err(invalid());
        }
    }
    if !matches!(req.version, 1 | 2)
        || (req.version == 1 && req.lms_package.is_some())
        || req
            .lms_package
            .as_deref()
            .is_some_and(|p| !matches!(p, "standard" | "premium"))
        || !is_uuid_v4_lower(&req.action_id)
        || !is_uuid_v4_lower(&req.draft_request_id)
        || !matches!(
            req.action.as_str(),
            "initial-licensed" | "adopt-licensed" | "renew"
        )
        || req
            .preceding_licence_sha256
            .as_deref()
            .is_some_and(|h| !is_lower_hex(h, 64))
        || req
            .existing_licence_sha256
            .as_deref()
            .is_some_and(|h| !is_lower_hex(h, 64))
        || !is_valid_reference(&req.agreement_reference)
        || !is_valid_release_commit(&req.release_commit)
        || req.limits.seat_count < 1
        || req.limits.storage_bytes < 1
        || !(1..=u64::from(u32::MAX)).contains(&req.limits.api_requests_per_minute)
        || ![
            &req.issued_at,
            &req.starts_at,
            &req.expires_at,
            &req.grace_until,
        ]
        .into_iter()
        .all(|s| is_utc_ms_iso(s))
    {
        return Err(invalid());
    }
    Ok(req)
}

/// Strictly parse a handover fulfilment request.
pub fn parse_fulfilment_request(input: &Value) -> Result<FulfilmentRequest, AcademyError> {
    let invalid = || {
        AcademyError::new(
            "academy_fulfilment_request_invalid",
            "Invalid private handover request.",
        )
    };
    let obj = input.as_object().ok_or_else(invalid)?;
    if obj.len() != 5
        || ![
            "version",
            "draft_request_id",
            "licence_action_id",
            "agreement_reference",
            "handover_reference",
        ]
        .iter()
        .all(|k| obj.contains_key(*k))
    {
        return Err(invalid());
    }
    let req: FulfilmentRequest = serde_json::from_value(input.clone()).map_err(|_| invalid())?;
    if req.version != 1
        || !is_uuid_v4_lower(&req.draft_request_id)
        || !is_uuid_v4_lower(&req.licence_action_id)
        || !is_valid_reference(&req.agreement_reference)
        || !is_valid_reference(&req.handover_reference)
    {
        return Err(invalid());
    }
    Ok(req)
}
