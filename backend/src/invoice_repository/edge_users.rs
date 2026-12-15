//! Signed legacy Edge calls. No delivery credentials or service routes.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, canonical::canonical,
    invitations_admin::InvitationsAdminRequest, period::stamp, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
super::api_routes::api_routes! {
 EDGE_USERS_ROUTES,EdgeUsersRequest,edge_users;
 Passport(Passport),"own_qualification_passport",false,passport;
 Lecturer(Invite),"reserve_invitation",true,invite;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyInvite {
    p_email: String,
    p_idempotency_key: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NormalizedInvite {
    p_invitation: Value,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Invite {
    Legacy(LegacyInvite),
    Normalized(NormalizedInvite),
}

async fn invite(db: &mut PgConnection, p: Invite) -> Result<Value> {
    let delivery = match &p {
        Invite::Legacy(_) => None,
        Invite::Normalized(input) => {
            let Some(normalized) = super::identity_worker::lecturer_input(&input.p_invitation)
            else {
                return Ok(json!({"http":400,"body":{"error":"invalid_request"}}));
            };
            Some(normalized)
        }
    };
    let (email, key) = match (&p, &delivery) {
        (Invite::Legacy(input), _) => (input.p_email.as_str(), input.p_idempotency_key.as_str()),
        (_, Some(input)) => (
            input["email"].as_str().ok_or(INVALID)?,
            input["idempotency_key"].as_str().ok_or(INVALID)?,
        ),
        _ => return Err(INVALID),
    };
    // Existing lecturer reservations defer the name to completion. Keep that
    // fingerprint so an in-flight retry across the upgrade remains idempotent.
    let input = serde_json::to_vec(&json!({
        "p_email":email, "p_display_name":"", "p_role":"lecturer",
        "p_organisation_id":null, "p_idempotency_key":key
    }))
    .map_err(|_| INVALID)?;
    let request = InvitationsAdminRequest::parse("/rest/v1/rpc/reserve_account_invitation", &input)
        .ok_or(INVALID)?;
    let actor:String=sqlx::query_scalar("select auth.uid()::text where current_setting('request.path',true)='/rpc/reserve_invitation'").fetch_optional(&mut *db).await?.ok_or(ReadError::Denied)?;
    sqlx::query("select set_config('request.path','/rpc/reserve_account_invitation',true)")
        .execute(&mut *db)
        .await?;
    super::access::authorize(db, &actor, "/rpc/reserve_account_invitation", false).await?;
    let result = request.invoke(db).await?;
    sqlx::query("select set_config('request.path','/rpc/reserve_invitation',true)")
        .execute(db)
        .await?;
    if let Some(delivery) = delivery {
        if result["status"] == "reserved" {
            result["invitation_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or(INVALID)?;
            return Ok(json!({"http":200,"body":result,"delivery":delivery}));
        }
        let http = match result["status"].as_str() {
            Some("throttled") => 429,
            Some("idempotency_conflict") => 409,
            _ => 200,
        };
        return Ok(json!({"http":http,"body":result}));
    }
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Passport {
    p_locale: String,
    p_as_of: String,
    #[serde(default)]
    p_render_lines: bool,
}

async fn passport(db: &mut PgConnection, p: Passport) -> Result<Value> {
    let owner=sqlx::query("select display_name,time_zone,declared,country,languages,teaching_experience from private.passport_owner").fetch_optional(&mut *db).await?.ok_or(ReadError::Denied)?;
    let observed = jiff::Timestamp::now();
    let issued = OffsetDateTime::parse(&p.p_as_of, &Rfc3339).map_err(|_| BAD)?;
    let age = i128::from(observed.as_microsecond()) * 1000 - issued.unix_timestamp_nanos();
    if !(-30_000_000_000..=300_000_000_000).contains(&age) || issued.nanosecond() % 1000 != 0 {
        return Err(BAD);
    }
    let issued_at = super::period::utc(
        jiff::Timestamp::from_microsecond(
            (issued.unix_timestamp_nanos() / 1000)
                .try_into()
                .map_err(|_| BAD)?,
        )
        .map_err(|_| BAD)?,
    );
    // Keep the database collation used by signed passports and the UUID
    // tie-breaker. Only a verified locale can select a column.
    macro_rules! entries {
        ($label:literal)=>{concat!(
            "select id::text,label_de,label_en,archived,verified,valid_until::text,record_version::bigint,
                    bound,withdrawn,original_name,version::bigint,sha256,bound_at::text
             from private.passport_topics order by lower(", $label, "),passport_topics.id limit 251"
        )};
    }
    let query = match p.p_locale.as_str() {
        "de" => entries!("label_de"),
        "en" => entries!("label_en"),
        _ => return Err(BAD),
    };
    let rows = sqlx::query(query).fetch_all(&mut *db).await?;
    if rows.len() > 250 {
        return Err(ReadError::TooLarge);
    }
    let versions = super::amendments::reduce(db, sqlx::query(PASSPORT_VERSIONS), 250).await?;
    let (topics, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
    let mut attestations = HashMap::<String, PgRow>::new();
    if !topics.is_empty() {
        for event in sqlx::query(PASSPORT_EVENTS)
            .bind(&topics)
            .bind(numbers)
            .fetch_all(db)
            .await?
        {
            if attestations
                .insert(event.try_get("topic_id")?, event)
                .is_some()
            {
                return Err(INVALID);
            }
        }
        if attestations.len() != topics.len() {
            return Err(INVALID);
        }
    }
    let qualifications = rows
        .iter()
        .map(|r| {
            let topic: &str = r.try_get("id")?;
            entry(r, attestations.get(topic), observed)
        })
        .collect::<Result<Vec<_>>>()?;
    let declared = if owner.try_get::<bool, _>("declared")? {
        json!({"country":owner.try_get::<Option<&str>,_>("country")?,"languages":owner.try_get::<Option<Vec<String>>,_>("languages")?,"teaching_experience":owner.try_get::<Option<&str>,_>("teaching_experience")?})
    } else {
        json!({"country":"","languages":[],"teaching_experience":""})
    };
    let facts = json!({"type":"qualification_passport","schema_version":1,"locale":p.p_locale,"issued_at":issued_at,
 "display_name":owner.try_get::<Option<&str>,_>("display_name")?,"time_zone":owner.try_get::<Option<&str>,_>("time_zone")?,
 "self_declared":declared,"qualifications":qualifications});
    let hash = format!("{:x}", Sha256::digest(canonical(&facts).as_bytes()));
    let lines = if p.p_render_lines {
        Some(render_passport(&facts, &hash)?)
    } else {
        None
    };
    let mut result = json!({"issued_at":issued_at,"hash":hash});
    result["data"] = facts;
    if let Some(lines) = lines {
        result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    }
    Ok(result)
}

fn entry(r: &PgRow, attestation_row: Option<&PgRow>, observed: jiff::Timestamp) -> Result<Value> {
    let verified = r.try_get::<bool, _>("verified")?;
    let until = r.try_get::<Option<&str>, _>("valid_until")?;
    let expired = match until {
        None | Some("infinity") => false,
        Some("-infinity") => true,
        Some(t) => stamp(t)? <= observed,
    };
    let status = if !verified {
        "unverified"
    } else if expired {
        "expired"
    } else {
        "verified"
    };
    let (evidence_status, evidence) = if !r.try_get::<bool, _>("bound")? {
        ("none", Value::Null)
    } else if r.try_get::<bool, _>("withdrawn")? {
        ("withdrawn", Value::Null)
    } else if let Some(hash) = r.try_get::<Option<&str>, _>("sha256")? {
        (
            "available",
            json!({
            "name":r.try_get::<&str,_>("original_name")?,"version":r.try_get::<i64,_>("version")?,"sha256":hash,"bound_at":instant(r.try_get("bound_at")?)?
            }),
        )
    } else {
        ("unavailable", Value::Null)
    };
    // Historical evidence can be withdrawn independently of a later binding.
    let attestation = if let Some(event) = attestation_row {
        json!({"at":instant(event.try_get::<&str,_>("created_at")?)?,"basis":event.try_get::<Option<&str>,_>("basis")?,"verified":event.try_get::<Option<bool>,_>("verified")?,
 "valid_until":event.try_get::<Option<&str>,_>("valid_until")?.map(instant).transpose()?,
 "evidence_sha256":event.try_get::<Option<&str>,_>("evidence_sha256")?,"evidence_withdrawn":event.try_get::<bool,_>("evidence_withdrawn")?})
    } else {
        Value::Null
    };
    Ok(
        json!({"topic_id":r.try_get::<&str,_>("id")?,"label_de":r.try_get::<Option<&str>,_>("label_de")?,"label_en":r.try_get::<Option<&str>,_>("label_en")?,
 "archived":r.try_get::<bool,_>("archived")?,"status":status,"verified":verified,"valid_until":until.map(instant).transpose()?,
 "record_version":r.try_get::<Option<i64>,_>("record_version")?.unwrap_or_default(),"current_evidence_status":evidence_status,"current_evidence":evidence,"attestation":attestation}),
    )
}

// Use the same authorized snapshot for the fingerprint and the localized PDF.
// Versions are rendered from integers, without passing through JS floats.
fn render_passport(data: &Value, hash: &str) -> Result<Vec<String>> {
    use crate::qualification_passport as doc;
    let profile = &data["self_declared"];
    let languages: Vec<_> = profile["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let entries = data["qualifications"].as_array().ok_or(INVALID)?;
    let versions: Vec<_> = entries
        .iter()
        .map(|q| {
            (
                q["record_version"].as_i64().map(|n| n.to_string()),
                q["current_evidence"]["version"]
                    .as_i64()
                    .map(|n| n.to_string()),
            )
        })
        .collect();
    let mut qualifications = Vec::with_capacity(entries.len());
    for (q, (record, version)) in entries.iter().zip(&versions) {
        let ev = &q["current_evidence"];
        let att = &q["attestation"];
        qualifications.push(doc::Qualification {
            label_de: q["label_de"].as_str(),
            label_en: q["label_en"].as_str(),
            status: q["status"].as_str().ok_or(INVALID)?,
            archived: q["archived"].as_bool().ok_or(INVALID)?,
            valid_until: q["valid_until"].as_str(),
            record_version: record.as_deref(),
            current_evidence_status: q["current_evidence_status"].as_str().ok_or(INVALID)?,
            current_evidence: ev.is_object().then(|| doc::CurrentEvidence {
                name: ev["name"].as_str(),
                version: version.as_deref(),
                sha256: ev["sha256"].as_str(),
                bound_at: ev["bound_at"].as_str(),
            }),
            attestation: att.is_object().then(|| doc::Attestation {
                at: att["at"].as_str(),
                basis: att["basis"].as_str().unwrap_or_default(),
                verified: att["verified"].as_bool().unwrap_or(false),
                evidence_sha256: att["evidence_sha256"].as_str(),
                evidence_withdrawn: att["evidence_withdrawn"].as_bool().unwrap_or(false),
            }),
        });
    }
    doc::passport_lines(&doc::Passport {
        hash,
        locale: data["locale"].as_str().ok_or(INVALID)?,
        document_type: data["type"].as_str().ok_or(INVALID)?,
        display_name: data["display_name"].as_str(),
        issued_at: data["issued_at"].as_str(),
        time_zone: data["time_zone"].as_str(),
        self_declared: doc::SelfDeclared {
            country: profile["country"].as_str(),
            languages: &languages,
            teaching_experience: profile["teaching_experience"].as_str(),
        },
        qualifications: &qualifications,
    })
    .map_err(|_| INVALID)
}

pub(super) const PASSPORT_VERSIONS: &str =
    "select topic_id::text,version from private.passport_versions limit 50001";
pub(super) const PASSPORT_EVENTS: &str =
    "select topic_id::text,created_at::text,basis::text,verified,valid_until::text,
 evidence_sha256,evidence_withdrawn from private.passport_attestations a
 join unnest($1::text[]::uuid[],$2::integer[]) picked(topic,revision)
 on a.topic_id=picked.topic and a.version=picked.revision limit 251";
