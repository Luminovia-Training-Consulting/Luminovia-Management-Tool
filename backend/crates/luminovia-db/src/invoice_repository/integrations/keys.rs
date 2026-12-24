use super::*;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyIntegrationKeysInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    p_organisation_id: String,
}
fn date(r: &PgRow, k: &str) -> Result<Option<String>> {
    r.try_get::<Option<&str>, _>(k)?
        .filter(|s| *s != "infinity")
        .map(instant)
        .transpose()
}
pub(super) async fn list(db: &mut PgConnection, p: Company) -> Result<Value> {
    let scope = CompanyScope::load(db, &p.p_organisation_id, false, false).await?;
    let rows = wire_read_dao::list(db).await?;
    let mut items = Vec::new();
    for r in rows {
        let purpose = text(&r, "purpose")?;
        let access = match purpose {
            "course-index" => "courses.read",
            "course-report" => "reports.read",
            "course-enrolment" => "enrolments.write",
            _ => return Err(INVALID),
        };
        let mut item = json!({"id":text(&r,"id")?,"label":text(&r,"label")?,"created_at":instant(text(&r,"created_at")?)?,
            "expires_at":date(&r,"expires_at")?,"revoked_at":date(&r,"revoked_at")?,"version":r.try_get::<i32,_>("version")?,
            "last_used_at":date(&r,"last_used_at")?,"scope":access});
        if scope.internal && scope.admin {
            item["webhook_eligible"] =
                json!(purpose == "course-index" && flag(&r, "issuer_authorized")?)
        }
        items.push(item)
    }
    Ok(Value::Array(items))
}
// All five original parameters are required, even when explicitly null.
fn nullable<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<T>, D::Error> {
    Option::<T>::deserialize(d)
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "IssueCompanyIntegrationKeyInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue {
    p_organisation_id: String,
    p_label: String,
    #[serde(deserialize_with = "nullable")]
    p_expires_at: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_rotate_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_expected_version: Option<i32>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "IssueScopedCompanyIntegrationKeyInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scoped {
    p_organisation_id: String,
    p_label: String,
    p_scope: String,
    #[serde(deserialize_with = "nullable")]
    p_expires_at: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_rotate_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_expected_version: Option<i32>,
}
pub(super) async fn issue(db: &mut PgConnection, p: Issue) -> Result<Value> {
    scoped(
        db,
        Scoped {
            p_organisation_id: p.p_organisation_id,
            p_label: p.p_label,
            p_expires_at: p.p_expires_at,
            p_rotate_id: p.p_rotate_id,
            p_expected_version: p.p_expected_version,
            p_scope: "courses.read".into(),
        },
    )
    .await
}
pub(super) async fn scoped(db: &mut PgConnection, p: Scoped) -> Result<Value> {
    let scope = CompanyScope::load(db, &p.p_organisation_id, false, true).await?;
    if scope.archived {
        return Err(DENIED);
    }
    let purpose = match p.p_scope.as_str() {
        "courses.read" => "course-index",
        "reports.read" => "course-report",
        "enrolments.write" => "course-enrolment",
        _ => return Err(BAD),
    };
    let label = p.p_label.trim_matches(' ');
    if !(1..=120).contains(&label.chars().count()) || label.contains('\0') {
        return Err(BAD);
    }
    let now = scope.now;
    let expires = match p.p_expires_at {
        Some(t) => {
            let at = t.parse::<Timestamp>().map_err(|_| BAD)?;
            if at <= now || at > now.checked_add(TERM).map_err(|_| BAD)? {
                return Err(BAD);
            }
            Some(utc(at))
        }
        None if scope.internal => None,
        None => return Err(BAD),
    };
    let rotate = p.p_rotate_id.as_deref().map(id).transpose()?;
    let entries = wire_read_dao::active_ids(db, utc(now), rotate.as_deref()).await?;
    if entries.len() >= 20 {
        return Err(ReadError::TooLarge);
    }
    let next = if let Some(key) = &rotate {
        setting(db, "key", key).await?;
        let version = wire_read_dao::locked_version(db, purpose)
            .await?
            .ok_or(STALE)?;
        if Some(version) != p.p_expected_version {
            return Err(STALE);
        }
        Some(version.checked_add(1).ok_or(STALE)?)
    } else {
        None
    };
    // The existing verifier hashes the lower-case hexadecimal text. The
    // raw credential never crosses the database boundary.
    let token = secret()?;
    let digest = Sha256::digest(token.as_bytes()).to_vec();
    let expiry = expires.as_deref().unwrap_or("infinity");
    let (key, version): (String, i32) = if let Some(next) = next {
        wire_read_dao::rotate(
            db,
            label,
            digest,
            expiry,
            next,
            p.p_expected_version,
            purpose,
        )
        .await?
        .ok_or(STALE)?
    } else {
        wire_read_dao::create(db, &scope.company, label, digest, expiry, purpose).await?
    };
    audit(
        db,
        if rotate.is_some() {
            "integration.rotated"
        } else {
            "integration.created"
        },
        &key,
        json!({"organisation_id":scope.company,"scope":p.p_scope,"expires_at":expires}),
    )
    .await?;
    Ok(json!({"id":key,"version":version,"credential":format!("lvi_{key}_{token}")}))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "RevokeCompanyIntegrationKeyInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Revoke {
    p_id: String,
    p_expected_version: i32,
}
pub(super) async fn revoke(db: &mut PgConnection, p: Revoke) -> Result<Value> {
    let key = id(&p.p_id)?;
    setting(db, "key", &key).await?;
    let company: String = crate::invoice_repository::projection_dao::integration_target()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    CompanyScope::load(db, &company, false, true).await?;
    let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let change = crate::invoice_repository::mutation_dao::update_integration_revoke_key(
        &mut *db,
        next,
        p.p_expected_version,
        Timestamp::now().to_string(),
    )
    .await?;
    if change.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(
        db,
        "integration.revoked",
        &key,
        json!({"organisation_id":company}),
    )
    .await?;
    Ok(Value::Null)
}
