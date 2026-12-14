use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Company {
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
    let rows=sqlx::query("select id::text,label,created_at::text,expires_at::text,revoked_at::text,version,last_used_at::text,purpose,issuer_authorized
        from private.integration_keys k order by k.created_at desc,k.id limit 100").fetch_all(db).await?;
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
#[serde(deny_unknown_fields)]
pub(super) struct Issue {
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
#[serde(deny_unknown_fields)]
pub(super) struct Scoped {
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
    let now = stamp(
        &sqlx::query_scalar::<_, String>("select transaction_timestamp()::text")
            .fetch_one(&mut *db)
            .await?,
    )?;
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
    let entries=sqlx::query("select id from private.integration_keys where revoked_at is null and expires_at>$1::text::timestamptz and id is distinct from $2::text::uuid limit 20")
        .bind(utc(now)).bind(&rotate).fetch_all(&mut *db).await?;
    if entries.len() >= 20 {
        return Err(ReadError::TooLarge);
    }
    let next = if let Some(key) = &rotate {
        setting(db, "key", key).await?;
        let version:i32=sqlx::query_scalar("select version from private.integration_manage_rotate where purpose=$1 and revoked_at is null for update")
            .bind(purpose).fetch_optional(&mut *db).await?.ok_or(STALE)?;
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
        sqlx::query_as("update private.integration_manage_rotate set label=$1,secret_hash=$2,issued_by=auth.uid(),
            expires_at=$3::text::timestamptz,version=$4,window_requests=0,window_started_at=null
            where version=$5 and purpose=$6 and revoked_at is null returning id::text,version")
            .bind(label).bind(digest).bind(expiry).bind(next).bind(p.p_expected_version).bind(purpose).fetch_optional(&mut *db).await?.ok_or(STALE)?
    } else {
        sqlx::query_as("insert into private.integration_manage_create(organisation_id,label,secret_hash,issued_by,expires_at,purpose)
            values($1::text::uuid,$2,$3,auth.uid(),$4::text::timestamptz,$5) returning id::text,version")
            .bind(&scope.company).bind(label).bind(digest).bind(expiry).bind(purpose).fetch_one(&mut *db).await?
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
#[serde(deny_unknown_fields)]
pub(super) struct Revoke {
    p_id: String,
    p_expected_version: i32,
}
pub(super) async fn revoke(db: &mut PgConnection, p: Revoke) -> Result<Value> {
    let key = id(&p.p_id)?;
    setting(db, "key", &key).await?;
    let company: String =
        sqlx::query_scalar("select organisation_id::text from private.integration_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    CompanyScope::load(db, &company, false, true).await?;
    let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let change=sqlx::query("update private.integration_revoke_key set revoked_at=transaction_timestamp(),version=$1 where version=$2 and revoked_at is null")
        .bind(next).bind(p.p_expected_version).execute(&mut *db).await?;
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
