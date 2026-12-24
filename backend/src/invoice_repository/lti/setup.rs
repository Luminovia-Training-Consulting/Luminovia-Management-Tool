use super::*;
mod wire_read_dao;

fn successor(version: i32) -> Result<i32> {
    version.checked_add(1).ok_or(STALE)
}

pub(in crate::invoice_repository) fn https(s: &str) -> bool {
    let Some(host) = origin(s) else { return false };
    let name = host.split(':').next().unwrap_or_default();
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.ends_with(|c: char| c.is_ascii_alphanumeric())
        && s[8..].contains('/')
        && s.chars().count() <= 1500
        && !s
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '#' | '\\'))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveCourseLtiToolInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_id: String,
    p_run_id: String,
    p_title: String,
    p_client_id: String,
    p_login_uri: String,
    p_redirect_uri: String,
    p_target_uri: String,
    p_active: bool,
    p_expected_version: i32,
}
pub(super) async fn save(db: &mut PgConnection, s: Save) -> Result<Value> {
    let reg = id(&s.p_id)?;
    let run = writer(db, Some(&s.p_run_id), &reg, "").await?;
    let title = s.p_title.trim_matches(' ');
    if s.p_expected_version < 0
        || !(1..=140).contains(&title.chars().count())
        || title.chars().any(char::is_control)
        || !(1..=255).contains(&s.p_client_id.len())
        || !s.p_client_id.bytes().all(|b| b.is_ascii_graphic())
        || ![&s.p_login_uri, &s.p_redirect_uri, &s.p_target_uri]
            .iter()
            .all(|u| https(u))
    {
        return Err(BAD);
    }
    let previous = crate::invoice_repository::projection_dao::placement_save()
        .row_optional(&mut *db)
        .await?;
    let next: i32 = if let Some(row) = previous {
        crate::invoice_repository::row_dao::placement_visible(&reg)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if text(&row, "client_id")? != s.p_client_id {
            return Err(BAD);
        }
        if row.try_get::<i32, _>("version")? != s.p_expected_version {
            return Err(STALE);
        }
        wire_read_dao::save_update(
            db,
            wire_read_dao::SaveUpdateArgs {
                title,
                login: s.p_login_uri,
                redirect: s.p_redirect_uri,
                target: s.p_target_uri,
                active: s.p_active,
                expected: s.p_expected_version,
                next: successor(s.p_expected_version)?,
            },
        )
        .await?
        .ok_or(STALE)?
    } else {
        if s.p_expected_version != 0 {
            return Err(STALE);
        }
        if dao::full(db).await? {
            return Err(BAD);
        }
        wire_read_dao::save_insert(
            db,
            wire_read_dao::SaveInsertArgs {
                reg: &reg,
                run: &run,
                title,
                client: s.p_client_id,
                login: s.p_login_uri,
                redirect: s.p_redirect_uri,
                target: s.p_target_uri,
                active: s.p_active,
            },
        )
        .await?
    };
    audit(
        db,
        &run,
        "course.lti_registration_saved",
        json!({"registration":reg,"version":next,"active":s.p_active}),
    )
    .await?;
    Ok(json!(next))
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ConfigureCourseLtiAdvantageInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Advantage {
    p_registration_id: String,
    p_expected_version: i32,
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue"))]
    p_public_key: Value,
    p_nrps: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ConfigureCourseLtiAgsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Ags {
    p_registration_id: String,
    p_expected_version: i32,
    p_ags: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ConfigureCourseLtiDeepLinkInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Selector {
    p_registration_id: String,
    p_expected_version: i32,
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue"))]
    p_selector_uri: Value,
}

pub(in crate::invoice_repository) fn jwk(v: &Value) -> Result<String> {
    let keys = v.as_object().ok_or(BAD)?;
    let part = |k: &str, min: usize, max: usize| {
        v[k].as_str().is_some_and(|s| {
            (min..=max).contains(&s.len())
                && s.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || matches!(b, b'_' | b'-')
                        || (k == "kid" && b == b'.')
                })
        })
    };
    if keys
        .keys()
        .any(|k| !matches!(k.as_str(), "kty" | "kid" | "n" | "e" | "alg" | "use"))
        || v["kty"] != "RSA"
        || !part("kid", 1, 80)
        || !part("n", 342, 683)
        || !part("e", 2, 8)
        || (!v["alg"].is_null() && v["alg"] != "RS256")
        || (!v["use"].is_null() && v["use"] != "sig")
    {
        return Err(BAD);
    }
    Ok(v.to_string())
}
pub(super) async fn advantage(db: &mut PgConnection, p: Advantage) -> Result<Value> {
    let reg = id(&p.p_registration_id)?;
    let run = writer(db, None, &reg, "").await?;
    if p.p_expected_version < 1 || (p.p_nrps && p.p_public_key.is_null()) {
        return Err(BAD);
    }
    let key = (!p.p_public_key.is_null())
        .then(|| jwk(&p.p_public_key))
        .transpose()?;
    // Removing the public key also disables grading. Replacing it
    // preserves the current setting under the same version predicate.
    let next = wire_read_dao::advantage(
        db,
        key,
        p.p_nrps,
        successor(p.p_expected_version)?,
        p.p_expected_version,
    )
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        &run,
        "course.lti_advantage_configured",
        json!({"registration":reg,"version":next,"nrps":p.p_nrps}),
    )
    .await?;
    Ok(json!(next))
}
pub(super) async fn ags(db: &mut PgConnection, p: Ags) -> Result<Value> {
    let reg = id(&p.p_registration_id)?;
    let run = writer(db, None, &reg, "").await?;
    if p.p_expected_version < 1 {
        return Err(BAD);
    }
    let next = wire_read_dao::ags(
        db,
        p.p_ags,
        p.p_expected_version,
        successor(p.p_expected_version)?,
    )
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        &run,
        "course.lti_ags_configured",
        json!({"registration":reg,"enabled":p.p_ags}),
    )
    .await?;
    Ok(json!(next))
}
pub(super) async fn selector(db: &mut PgConnection, p: Selector) -> Result<Value> {
    let reg = id(&p.p_registration_id)?;
    let run = writer(db, None, &reg, "").await?;
    if p.p_expected_version < 1 {
        return Err(BAD);
    }
    let uri = match p.p_selector_uri {
        Value::Null => None,
        Value::String(s) if https(&s) => Some(s),
        _ => return Err(BAD),
    };
    let next = wire_read_dao::selector(
        db,
        uri.clone(),
        p.p_expected_version,
        successor(p.p_expected_version)?,
    )
    .await?
    .ok_or(STALE)?;
    audit(
        db,
        &run,
        "course.lti_deep_link_configured",
        json!({"registration":reg,"version":next,"enabled":uri.is_some()}),
    )
    .await?;
    Ok(json!(next))
}
