//! Offline first-install handover for an explicitly reviewed Auth identity.
//! This runs inside the signed Academy bootstrap transaction after the
//! installation, seat revision and Auth/profile/role tables have been locked.
//! No web route, role, user metadata or profile reactivation is involved.
use super::*;

#[path = "../../profile_reference.rs"]
mod reference;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Handover {
    installation_id: String,
    release_commit: String,
    auth_id: String,
    email: String,
    created_at: String,
}

pub(super) async fn provision(
    db: &mut PgConnection,
    terms: &Terms,
    id: &str,
    raw: &str,
    completed: bool,
) -> Result<()> {
    require(raw.len() <= 2048 && raw.trim_start().starts_with('{'))?;
    let handover: Handover = serde_json::from_str(raw)?;
    require(
        handover.installation_id == terms.installation_id
            && handover.release_commit == terms.release_commit
            && handover.auth_id == id
            && handover.email.contains('@')
            && handover.email.len() <= 254
            && handover.email.is_ascii()
            && handover.email.bytes().all(|b| b.is_ascii_graphic()),
    )?;
    let created = OffsetDateTime::parse(&handover.created_at, &Rfc3339)?;
    // Only GoTrue-owned columns. Never read passwords, factors or user metadata.
    let row = sqlx::query("select u.email,u.created_at::text,u.email_confirmed_at::text,
        u.last_sign_in_at::text,u.banned_until::text,u.deleted_at::text,
        u.is_anonymous,u.is_sso_user,u.aud,u.role,i.pinned_at::text,clock_timestamp()::text as observed
        from auth.users u cross join private.installation_identity i
        where u.id=$1::text::uuid and i.singleton and i.installation_id=$2::text::uuid
        and i.edition=$3 for update of u")
        .bind(id)
        .bind(&terms.installation_id)
        .bind(&terms.edition)
        .fetch_one(&mut *db)
        .await?;
    let pinned = licence::instant(row.try_get("pinned_at")?)?;
    let confirmed = licence::instant(row.try_get("email_confirmed_at")?)?;
    let now = licence::instant(row.try_get("observed")?)?;
    require(
        row.try_get::<&str, _>("email")?
            .eq_ignore_ascii_case(&handover.email)
            && created == licence::instant(row.try_get("created_at")?)?
            && created >= pinned
            && confirmed >= pinned
            && created <= now
            && confirmed <= now
            && row.try_get::<&str, _>("role")? == "authenticated"
            && row.try_get::<&str, _>("aud")? == "authenticated"
            && !row.try_get::<bool, _>("is_sso_user")?
            && !row.try_get::<bool, _>("is_anonymous")?
            && row.try_get::<Option<&str>, _>("deleted_at")?.is_none()
            && row.try_get::<Option<&str>, _>("banned_until")?.is_none(),
    )?;
    // A replay only validates the original evidence. The caller must still
    // match the immutable receipt, active profile and actual admin role.
    if completed {
        return Ok(());
    }

    require(row.try_get::<Option<&str>, _>("last_sign_in_at")?.is_none())?;
    for sql in [
        "select 1 from auth.users where id<>$1::text::uuid limit 1",
        "select 1 from private.deletion_operations where kind='account' and target_id=$1::text::uuid limit 1",
        "select 1 from private.deletion_plans where kind='account' and target_id=$1::text::uuid limit 1",
    ] {
        require(
            sqlx::query(sql)
                .bind(id)
                .fetch_optional(&mut *db)
                .await?
                .is_none(),
        )?;
    }
    for sql in [
        "select 1 from public.user_roles limit 1",
        "select 1 from private.academy_course_access limit 1",
        "select 1 from private.academy_account_requests limit 1",
        "select 1 from private.academy_first_administrator limit 1",
    ] {
        require(sqlx::query(sql).fetch_optional(&mut *db).await?.is_none())?;
    }
    // An existing profile (including a disabled one) is never replaced.
    // If synchronous provision already succeeded, resume ordinary admission.
    if sqlx::query("select id from public.profiles where id=$1::text::uuid for update")
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Ok(());
    }
    for sql in [
        "select 1 from public.profiles limit 1",
        "select 1 from private.delivery_preferences limit 1",
        "select 1 from private.notification_preferences limit 1",
    ] {
        require(sqlx::query(sql).fetch_optional(&mut *db).await?.is_none())?;
    }
    let reference = reference::generate().map_err(|_| "profile_reference_unavailable")?;
    // Only this newly inserted profile can receive defaults. An old
    // installation may already have populated them during the insert.
    let zone:String=sqlx::query_scalar(
        "insert into public.profiles(id,luminovia_user_id) values($1::text::uuid,$2) returning time_zone"
    ).bind(id).bind(&reference).fetch_one(&mut *db).await?;
    let preferences = sqlx::query(
        "select d.user_id::text delivery,n.user_id::text inbox
        from public.profiles p
        left join private.delivery_preferences d on d.user_id=p.id
        left join private.notification_preferences n on n.user_id=p.id
        where p.id=$1::text::uuid",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if preferences
        .try_get::<Option<&str>, _>("delivery")?
        .is_none()
    {
        sqlx::query(
            "insert into private.delivery_preferences(user_id,time_zone) values($1::text::uuid,$2)",
        )
        .bind(id)
        .bind(zone)
        .execute(&mut *db)
        .await?;
    }
    if preferences.try_get::<Option<&str>, _>("inbox")?.is_none() {
        sqlx::query("insert into private.notification_preferences(user_id) values($1::text::uuid)")
            .bind(id)
            .execute(&mut *db)
            .await?;
    }
    sqlx::query(
        "select p.id from public.profiles p
        join private.delivery_preferences d on d.user_id=p.id and d.time_zone=p.time_zone
        join private.notification_preferences n on n.user_id=p.id
        where p.id=$1::text::uuid and p.luminovia_user_id=$2 and p.active",
    )
    .bind(id)
    .bind(reference)
    .fetch_one(db)
    .await?;
    Ok(())
}
