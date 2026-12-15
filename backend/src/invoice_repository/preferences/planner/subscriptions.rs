use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Save {
    p_id: Option<String>,
    p_label: String,
    p_include_private: bool,
    p_token: String,
    p_expected_version: i32,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Revoke {
    p_id: String,
    p_expected_version: i32,
}
fn public(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":text(r,"id")?,"label":text(r,"label")?,"include_private":r.try_get::<bool,_>("include_private")?,
 "version":r.try_get::<i32,_>("version")?,"expires_at":date(r,"expires_at")?,"revoked_at":date(r,"revoked_at")?,"created_at":date(r,"created_at")?}),
    )
}
pub(in super::super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows=sqlx::query("select id::text,label,include_private,expires_at::text,revoked_at::text,version,created_at::text
 from private.planner_links s order by s.created_at desc,s.id").fetch_all(db).await?;
    Ok(Value::Array(
        rows.iter().map(public).collect::<Result<_>>()?,
    ))
}
pub(in super::super) async fn revoke(db: &mut PgConnection, r: Revoke) -> Result<Value> {
    let id = key(&r.p_id)?;
    let version: i32 = sqlx::query_scalar(
        "select version from private.planner_write_links where id=$1::text::uuid for update",
    )
    .bind(&id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if version != r.p_expected_version {
        return Err(STALE);
    }
    let result=sqlx::query("update private.planner_write_links set revoked_at=$2::text::timestamptz,updated_at=$2::text::timestamptz,version=$3 where id=$1::text::uuid and version=$4")
 .bind(id).bind(utc(Timestamp::now())).bind(version.checked_add(1).ok_or(STALE)?).bind(version).execute(db).await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    Ok(json!(true))
}
pub(in super::super) async fn save(db: &mut PgConnection, s: Save) -> Result<Value> {
    let id = s.p_id.as_deref().map(key).transpose()?;
    let client = key(&s.p_client_id)?;
    let version = s.p_expected_version;
    let now = Timestamp::now();
    let label = s.p_label.trim_matches(' ');
    if !(1..=80).contains(&label.chars().count())
        || s.p_token.len() != 64
        || !s
            .p_token
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(BAD);
    }
    if id.is_none() && version != 0 {
        return Err(STALE);
    }
    let hash = digest(&s.p_token);
    let until = utc(now + SignedDuration::from_hours(90 * 24));
    let existing=sqlx::query("select id::text,version,rotation_client_id::text,rotation_expected_version,token_hash,label,include_private,
 expires_at::text,revoked_at::text,created_at::text from private.planner_write_links
 where id=$1::text::uuid or ($1::text is null and client_id=$2::text::uuid) for update")
 .bind(&id).bind(&client).fetch_optional(&mut *db).await?;
    let next = version.checked_add(1).ok_or(STALE)?;
    let saved = if let Some(row) = existing {
        if id.is_none()
            || row.try_get::<Option<&str>, _>("rotation_client_id")? == Some(client.as_str())
        {
            if text(&row, "token_hash")? != hash
                || text(&row, "label")? != label
                || row.try_get::<bool, _>("include_private")? != s.p_include_private
                || (id.is_some()
                    && row.try_get::<Option<i32>, _>("rotation_expected_version")? != Some(version))
            {
                return Err(BAD);
            }
            if date(&row, "revoked_at")?.is_some() || stamp(text(&row, "expires_at")?)? <= now {
                return Err(if id.is_some() { STALE } else { DENIED });
            }
            if id.is_some() && row.try_get::<i32, _>("version")? != next {
                return Err(STALE);
            }
            return public(&row);
        }
        if row.try_get::<i32, _>("version")? != version {
            return Err(STALE);
        }
        sqlx::query("update private.planner_write_links set rotation_client_id=$2::text::uuid,rotation_expected_version=$3,label=$4,
 token_hash=$5,include_private=$6,expires_at=$7::text::timestamptz,revoked_at=null,version=$8,updated_at=$9::text::timestamptz
 where id=$1::text::uuid and version=$3 returning id::text,label,include_private,expires_at::text,revoked_at::text,version,created_at::text")
 .bind(id).bind(client).bind(version).bind(label).bind(hash).bind(s.p_include_private).bind(until).bind(next).bind(utc(now))
 .fetch_optional(db).await?.ok_or(STALE)?
    } else {
        if id.is_some() {
            return Err(DENIED);
        }
        if crate::invoice_repository::quota::reached(
            db,
            sqlx::query("select 1 from private.planner_links limit 1 offset $1"),
            20,
        )
        .await?
        {
            return Err(STALE);
        }
        sqlx::query("insert into private.planner_write_links(user_id,label,token_hash,include_private,client_id,expires_at)
 values(auth.uid(),$1,$2,$3,$4::text::uuid,$5::text::timestamptz)
 returning id::text,label,include_private,expires_at::text,revoked_at::text,version,created_at::text")
 .bind(label).bind(hash).bind(s.p_include_private).bind(client).bind(until).fetch_one(db).await?
    };
    public(&saved)
}
