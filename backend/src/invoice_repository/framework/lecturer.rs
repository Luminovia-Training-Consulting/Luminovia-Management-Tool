use super::{
    BAD, DENIED, Deserialize, LIMIT, PgConnection, Result, Row, Timestamp, Value, bounded, json,
    parse_uuid_bytes, stamp, utc,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Candidate {
    p_user_id: String,
    p_version_id: Option<String>,
}
fn master() -> String {
    "master".into()
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    p_user_id: String,
    p_document_version_id: String,
    p_client_id: String,
    #[serde(default = "master")]
    p_kind: String,
    p_title: String,
    p_parent_id: Option<String>,
    p_effective_from: String,
    p_expires_at: Option<String>,
}
async fn authorized(db: &mut PgConnection) -> Result<()> {
    if !sqlx::query_scalar::<_, bool>("select allowed from private.contract_staff")
        .fetch_one(db)
        .await?
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(super) async fn candidates(db: &mut PgConnection, input: Candidate) -> Result<Value> {
    parse_uuid_bytes(&input.p_user_id).map_err(|_| BAD)?;
    authorized(db).await?;
    // A reviewer opening a PDF needs one current, unregistered version.
    // Keep the existing list shape and avoid enumerating unrelated files.
    if let Some(version) = input.p_version_id {
        parse_uuid_bytes(&version).map_err(|_| BAD)?;
        let row = sqlx::query_as::<_, (String, String, String, String, String)>(
            "select owner_id::text,document_id::text,version_id::text,original_name,sha256
             from private.contract_candidates
             where owner_id=$1::text::uuid and version_id=$2::text::uuid",
        )
        .bind(input.p_user_id)
        .bind(version)
        .fetch_optional(db)
        .await?;
        return Ok(match row {
            Some((owner, document, version, name, sha)) => json!([{
                "user_id":owner,"document_id":document,"version_id":version,
                "file_name":name,"sha256":sha
            }]),
            None => json!([]),
        });
    }
    let rows = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select version_id::text,original_name from private.contract_candidates
        where owner_id=$1::text::uuid order by created_at desc,document_id limit $2",
        )
        .bind(input.p_user_id)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, name)| json!({"version_id":id,"file_name":name}))
            .collect(),
    ))
}
fn key(raw: &str) -> Result<String> {
    parse_uuid_bytes(raw).map_err(|_| BAD)?;
    Ok(raw.to_ascii_lowercase())
}
fn submitted(raw: &str) -> Result<Timestamp> {
    let value = raw.parse::<Timestamp>().map_err(|_| BAD)?;
    if value.as_nanosecond() % 1000 != 0 {
        return Err(BAD);
    }
    Ok(value)
}
pub(super) async fn register(db: &mut PgConnection, input: Registration) -> Result<Value> {
    authorized(db).await?;
    let user = key(&input.p_user_id)?;
    let document = key(&input.p_document_version_id)?;
    let client = key(&input.p_client_id)?;
    let parent = input.p_parent_id.as_deref().map(key).transpose()?;
    let name = input.p_title.trim();
    let kind = input.p_kind.as_str();
    let from = submitted(&input.p_effective_from)?;
    let end = input.p_expires_at.as_deref().map(submitted).transpose()?;
    if !(1..=200).contains(&name.chars().count())
        || !matches!(kind, "master" | "addendum")
        || (kind == "addendum") != parent.is_some()
        || end.is_some_and(|t| t <= from)
    {
        return Err(BAD);
    }
    // Check an actor-bound retry before requiring an unregistered PDF.
    let prior=sqlx::query("select id::text,user_id::text,document_version_id::text,title,effective_from::text,
        expires_at::text,kind,parent_contract_id::text from private.contract_versions where registered_by=auth.uid() and client_id=$1::text::uuid")
        .bind(&client).fetch_optional(&mut *db).await?;
    if let Some(row) = prior {
        if row.try_get::<&str, _>("user_id")? != user
            || row.try_get::<Option<&str>, _>("document_version_id")? != Some(&document)
            || row.try_get::<&str, _>("title")? != name
            || stamp(row.try_get("effective_from")?)? != from
            || row
                .try_get::<Option<&str>, _>("expires_at")?
                .map(stamp)
                .transpose()?
                != end
            || row.try_get::<&str, _>("kind")? != kind
            || row.try_get::<Option<&str>, _>("parent_contract_id")? != parent.as_deref()
        {
            return Err(BAD);
        }
        return Ok(json!(row.try_get::<&str, _>("id")?));
    }
    let sha:String=sqlx::query_scalar("select sha256 from private.contract_candidates where version_id=$1::text::uuid
        and owner_id=$2::text::uuid and exists(select from private.contract_accounts a where a.id=owner_id)")
        .bind(&document).bind(&user).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if let Some(id) = &parent {
        sqlx::query("select id from private.contract_versions where id=$1::text::uuid and user_id=$2::text::uuid and document_version_id is not null")
            .bind(id).bind(&user).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    }
    let version = super::super::ordered_rows::number(
        db,
        sqlx::query(
            "select version::int from private.contract_versions where user_id=$1::text::uuid",
        )
        .bind(&user),
    )
    .await?
    .unwrap_or_default()
    .checked_add(1)
    .ok_or(BAD)?;
    let status = if end.is_some_and(|until| until <= Timestamp::now()) {
        "expired"
    } else {
        "active"
    };
    let saved:String=sqlx::query_scalar("insert into private.contract_versions(user_id,status,effective_from,expires_at,version,title,kind,
        parent_contract_id,document_version_id,document_sha256,registered_by,client_id) values($1::text::uuid,$2,$3::text::timestamptz,
        $4::text::timestamptz,$5,$6,$7,$8::text::uuid,$9::text::uuid,$10,auth.uid(),$11::text::uuid) returning id::text")
        .bind(&user).bind(status).bind(utc(from)).bind(end.map(utc)).bind(version).bind(name).bind(kind)
        .bind(parent).bind(&document).bind(sha).bind(&client).fetch_one(&mut *db).await?;
    let detail = json!({"user_id":user,"version":version,"document_version_id":document,"basis":"externally_executed_document"});
    sqlx::query(crate::admin_activity::CONTRACT_AUDIT)
        .bind(&saved)
        .bind(detail.to_string())
        .execute(&mut *db)
        .await?;
    crate::invoice_repository::notification_create::Notice::Contract(&user)
        .insert(db, &saved)
        .await?;
    Ok(json!(saved))
}
