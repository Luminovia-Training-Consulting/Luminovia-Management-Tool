use super::*;
pub(super) async fn bootstrap(
    db: &mut PgConnection,
    t: &Terms,
    id: &str,
    handover: Option<&str>,
) -> Result<()> {
    require(
        id.parse::<luminovia_backend::identifiers::UserId>()?
            .to_string()
            == id,
    )?;
    licence::stored_active(db, t).await?;
    luminovia_backend::invoice_repository::advance_installation_seat_revision(db)
        .await
        .map_err(|_| "seat_revision")?;
    sqlx::query(
        "lock table auth.users,public.profiles,public.user_roles in share row exclusive mode",
    )
    .execute(&mut *db)
    .await?;
    let previous:Option<String>=sqlx::query_scalar("select administrator_id::text from private.academy_first_administrator where installation_id=$1::text::uuid").bind(&t.installation_id).fetch_optional(&mut *db).await?;
    if let Some(input) = handover {
        first_profile::provision(db, t, id, input, previous.is_some()).await?;
    }
    if let Some(previous) = previous {
        require(previous == id)?;
        sqlx::query("select p.id from public.profiles p join public.user_roles r on r.user_id=p.id where p.id=$1::text::uuid and p.active and r.role='admin'").bind(id).fetch_one(db).await?;
        return Ok(());
    }
    require(sqlx::query("select 1 from public.user_roles where role in('owner','admin') or user_id=$1::text::uuid limit 1")
 .bind(id).fetch_optional(&mut *db).await?.is_none())?;
    // Keep the activation decision local without sending the address to
    // the operator process. The table locks above also cover GoTrue changes.
    let account = sqlx::query(
        "select p.active, u.email_confirmed_at::text confirmed, u.email<>'' has_address
        from auth.users u join public.profiles p on p.id=u.id
        where u.id=$1::text::uuid for update of p",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    require(
        account.try_get::<bool, _>("active")?
            && account.try_get::<Option<&str>, _>("confirmed")?.is_some()
            && account.try_get::<Option<bool>, _>("has_address")? == Some(true),
    )?;
    let used =
        luminovia_backend::invoice_repository::installation_occupancy(db, &t.installation_id)
            .await
            .map_err(|_| "capacity")?;
    require(used < t.limits.seat_count)?;
    let mode: String = sqlx::query_scalar(
        "select mode from private.privileged_authenticator_policy where singleton for share",
    )
    .fetch_one(&mut *db)
    .await?;
    if mode == "required" {
        sqlx::query("select 1 from auth.mfa_factors where user_id=$1::text::uuid and factor_type='totp' and status='verified' limit 1")
            .bind(id)
            .fetch_one(&mut *db)
            .await?;
    } else {
        require(matches!(mode.as_str(), "disabled" | "enrolment"))?;
    }
    licence::stored_active(db, t).await?;
    require(
        sqlx::query("insert into public.user_roles(user_id,role) values($1::text::uuid,'admin')")
            .bind(id)
            .execute(&mut *db)
            .await?
            .rows_affected()
            == 1,
    )?;
    require(sqlx::query("insert into private.academy_first_administrator(installation_id,administrator_id,release_commit) values($1::text::uuid,$2::text::uuid,$3)")
 .bind(&t.installation_id).bind(id).bind(&t.release_commit).execute(db).await?.rows_affected()==1)
}
