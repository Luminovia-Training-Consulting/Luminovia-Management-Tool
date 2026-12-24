mod wire_read_dao;
use super::{
    BAD, DENIED, Deserialize, PgConnection, Result, Row, Timestamp, Value, bounded, json,
    parse_uuid_bytes, stamp, utc,
};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ContractRegistrationCandidatesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Candidate {
    p_user_id: String,
    p_version_id: Option<String>,
}
fn master() -> String {
    "master".into()
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RegisterExecutedContractInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Registration {
    p_user_id: String,
    p_document_version_id: String,
    p_client_id: String,
    #[serde(default = "master")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_kind: String,
    p_title: String,
    p_parent_id: Option<String>,
    p_effective_from: String,
    p_expires_at: Option<String>,
}
async fn authorized(db: &mut PgConnection) -> Result<()> {
    if !crate::invoice_repository::projection_dao::contract_staff()
        .scalar_one::<bool>(db)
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
        let row = wire_read_dao::candidate(db, &input.p_user_id, &version).await?;
        return Ok(match row {
            Some((owner, document, version, name, sha)) => json!([{
                "user_id":owner,"document_id":document,"version_id":version,
                "file_name":name,"sha256":sha
            }]),
            None => json!([]),
        });
    }
    let rows = bounded(
        crate::invoice_repository::projection_dao::contract_candidates_bounded_by_owner_id(
            &input.p_user_id,
        )
        .record_all::<(String, String)>(db)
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
    let prior = wire_read_dao::prior(db, &client).await?;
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
    let sha = wire_read_dao::sha(db, &document, &user)
        .await?
        .ok_or(DENIED)?;
    if let Some(id) = &parent
        && !wire_read_dao::parent(db, id, &user).await?
    {
        return Err(BAD);
    }
    let version = wire_read_dao::version(db, &user)
        .await?
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(BAD)?;
    let status = if end.is_some_and(|until| until <= Timestamp::now()) {
        "expired"
    } else {
        "active"
    };
    let saved = super::dao::register(
        db,
        super::dao::Contract {
            user: &user,
            status,
            from: utc(from),
            until: end.map(utc),
            version,
            name,
            kind,
            parent,
            document: &document,
            sha,
            client: &client,
        },
    )
    .await?;
    let detail = json!({"user_id":user,"version":version,"document_version_id":document,"basis":"externally_executed_document"});
    crate::invoice_repository::journal_dao::contract_audit(&mut *db, &saved, &(detail.to_string()))
        .await?;
    crate::invoice_repository::notification_create::Notice::Contract(&user)
        .insert(db, &saved)
        .await?;
    Ok(json!(saved))
}
