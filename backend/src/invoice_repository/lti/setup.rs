use super::*;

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
#[serde(deny_unknown_fields)]
pub(super) struct Save {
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
    let previous = sqlx::query("select client_id,version from private.placement_save for update")
        .fetch_optional(&mut *db)
        .await?;
    let next: i32 = if let Some(row) = previous {
        sqlx::query("select id from private.placement_visible where id=$1::text::uuid")
            .bind(&reg)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if text(&row, "client_id")? != s.p_client_id {
            return Err(BAD);
        }
        if row.try_get::<i32, _>("version")? != s.p_expected_version {
            return Err(STALE);
        }
        sqlx::query_scalar("update private.placement_save set title=$1,login_uri=$2,redirect_uri=$3,target_uri=$4,active=$5,version=$7 where version=$6 returning version")
 .bind(title).bind(s.p_login_uri).bind(s.p_redirect_uri).bind(s.p_target_uri).bind(s.p_active).bind(s.p_expected_version).bind(successor(s.p_expected_version)?).fetch_optional(&mut *db).await?.ok_or(STALE)?
    } else {
        if s.p_expected_version != 0 {
            return Err(STALE);
        }
        const MAX_REGISTRATIONS: i64 = 20;
        let registrations =
            sqlx::query("select 1 from private.placement_registration_facts limit $1")
                .bind(MAX_REGISTRATIONS)
                .fetch_all(&mut *db)
                .await?;
        if registrations.len() as i64 >= MAX_REGISTRATIONS {
            return Err(BAD);
        }
        sqlx::query_scalar("insert into private.placement_save(id,run_id,title,client_id,login_uri,redirect_uri,target_uri,active) values($1::text::uuid,$2::text::uuid,$3,$4,$5,$6,$7,$8) returning version")
 .bind(&reg).bind(&run).bind(title).bind(s.p_client_id).bind(s.p_login_uri).bind(s.p_redirect_uri).bind(s.p_target_uri).bind(s.p_active).fetch_one(&mut *db).await?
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
#[serde(deny_unknown_fields)]
pub(super) struct Advantage {
    p_registration_id: String,
    p_expected_version: i32,
    p_public_key: Value,
    p_nrps: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ags {
    p_registration_id: String,
    p_expected_version: i32,
    p_ags: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    p_registration_id: String,
    p_expected_version: i32,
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
    let sql = if key.is_some() {
        "update private.placement_configure set tool_public_key=$1::text::jsonb,
         nrps_enabled=$2,version=$3 where version=$4 returning version"
    } else {
        "update private.placement_configure set tool_public_key=$1::text::jsonb,
         nrps_enabled=$2,ags_enabled=false,version=$3 where version=$4 returning version"
    };
    let next: i32 = sqlx::query_scalar(sql)
        .bind(key.as_deref())
        .bind(p.p_nrps)
        .bind(successor(p.p_expected_version)?)
        .bind(p.p_expected_version)
        .fetch_optional(&mut *db)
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
    let next:i32=sqlx::query_scalar("update private.placement_configure set ags_enabled=$1,version=$3 where version=$2 and (not $1 or tool_public_key is not null) returning version")
 .bind(p.p_ags).bind(p.p_expected_version).bind(successor(p.p_expected_version)?).fetch_optional(&mut *db).await?.ok_or(STALE)?;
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
    let next:i32=sqlx::query_scalar("update private.placement_configure set deep_link_uri=$1,version=$3 where version=$2 and ($1::text is null or tool_public_key is not null) returning version")
 .bind(uri.as_deref()).bind(p.p_expected_version).bind(successor(p.p_expected_version)?).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    audit(
        db,
        &run,
        "course.lti_deep_link_configured",
        json!({"registration":reg,"version":next,"enabled":uri.is_some()}),
    )
    .await?;
    Ok(json!(next))
}
