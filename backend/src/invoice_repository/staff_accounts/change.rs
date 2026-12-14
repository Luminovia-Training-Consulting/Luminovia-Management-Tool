use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Membership {
    p_user_id: String,
    p_organisation_id: String,
    #[serde(default)]
    p_remove: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Roles {
    p_user_id: String,
    p_roles: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Company {
    p_user_id: String,
    p_roles: Vec<String>,
    p_organisation_id: String,
}
fn nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Participant {
    p_user_id: String,
    p_roles: Vec<String>,
    p_organisation_id: String,
    #[serde(deserialize_with = "nullable")]
    p_class_id: Option<String>,
    #[serde(deserialize_with = "nullable")]
    p_client_organisation_id: Option<String>,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
async fn lock(db: &mut PgConnection, user: &str) -> Result<Actor> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('portal-user-activation',0))")
        .execute(&mut *db)
        .await?;
    catalogue::context(db, user).await?;
    sqlx::query("select id from private.catalogue_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.catalogue_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    Actor::load(db).await
}
async fn current(db: &mut PgConnection, user: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar("select role::text from private.staff_accounts_roles where user_id=$1::text::uuid order by role").bind(user).fetch_all(db).await?)
}
pub(super) async fn membership(db: &mut PgConnection, p: Membership) -> Result<Value> {
    let user = id(&p.p_user_id)?;
    let org = id(&p.p_organisation_id)?;
    let a = lock(db, &user).await?;
    if !a.memberships {
        return Err(DENIED);
    }
    let roles = current(db, &user).await?;
    if !(a.manages(&user, &roles) || user == a.id && (a.authority == 3 || a.owner)) {
        return Err(DENIED);
    }
    let active: bool =
        sqlx::query_scalar("select active from private.staff_accounts_target for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    if !p.p_remove && (!active || !roles.iter().any(|r| r == "client")) {
        return Err(BAD);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('client-membership:'||$1,0)),set_config('luminovia.staff_company',$2,true)").bind(&user).bind(&org).execute(&mut *db).await?;
    sqlx::query(
        "select id from private.staff_accounts_company where $1 or archived_at is null for share",
    )
    .bind(p.p_remove)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let changed=sqlx::query("update private.staff_accounts_memberships set removed_at=$1::text::timestamptz where user_id=$2::text::uuid and organisation_id=$3::text::uuid")
       .bind(p.p_remove.then(||jiff::Timestamp::now().to_string())).bind(&user).bind(&org).execute(&mut *db).await?;
    if changed.rows_affected() == 0 {
        sqlx::query("insert into private.staff_accounts_memberships(user_id,organisation_id,removed_at) values($1::text::uuid,$2::text::uuid,$3::text::timestamptz)")
           .bind(&user).bind(&org).bind(p.p_remove.then(||jiff::Timestamp::now().to_string())).execute(&mut *db).await?;
    }
    let event = if p.p_remove {
        "client.membership_removed"
    } else {
        "client.membership_added"
    };
    sqlx::query("insert into private.staff_accounts_audit(actor_id,resource_id,action,details) values(auth.uid(),$1::text::uuid,$2,$3::text::jsonb)").bind(&user).bind(event).bind(json!({"organisation_id":org}).to_string()).execute(db).await?;
    Ok(Value::Null)
}
async fn update(
    db: &mut PgConnection,
    target: &str,
    roles: Vec<String>,
    company: Option<String>,
    placement: Option<String>,
    class: Option<String>,
) -> Result<Value> {
    let user = id(target)?;
    let a = lock(db, &user).await?;
    if !a.grants
        || placement.is_some() && (user == a.id || !a.courses)
        || company.is_some() && !a.memberships
    {
        return Err(DENIED);
    }
    let prior = current(db, &user).await?;
    if user != a.id && !a.manages(&user, &prior) {
        return Err(DENIED);
    }
    let payload = json!({"p_user_id":user,"p_roles":roles,"p_expected_roles":prior,"p_organisation_id":company,"p_participant_organisation_id":placement,"p_participant_class_id":class});
    let body = serde_json::to_vec(&payload).map_err(|_| INVALID)?;
    let command =
        catalogue::CatalogueRequest::parse("/rest/v1/rpc/set_account_roles_checked", &body)
            .ok_or(BAD)?;
    // The checked writer and its database views require this exact path. Its
    // transaction ends immediately after this call, with no subsequent work.
    sqlx::query("select set_config('request.path','/rpc/set_account_roles_checked',true)")
        .execute(&mut *db)
        .await?;
    command.invoke(db).await
}
pub(super) async fn roles(db: &mut PgConnection, p: Roles) -> Result<Value> {
    update(db, &p.p_user_id, p.p_roles, None, None, None).await
}
pub(super) async fn company(db: &mut PgConnection, p: Company) -> Result<Value> {
    update(
        db,
        &p.p_user_id,
        p.p_roles,
        Some(p.p_organisation_id),
        None,
        None,
    )
    .await?;
    Ok(Value::Null)
}
pub(super) async fn participant(db: &mut PgConnection, p: Participant) -> Result<Value> {
    update(
        db,
        &p.p_user_id,
        p.p_roles,
        p.p_client_organisation_id,
        Some(p.p_organisation_id),
        p.p_class_id,
    )
    .await
}
