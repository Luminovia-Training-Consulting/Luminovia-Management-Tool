//! Commercial RPCs share the same scoped contract data and paging rules.
use super::{super::records::instant, *};
pub(super) const MONTHLY: &str = "/rest/v1/rpc/company_monthly_spending_window";
pub(super) const REQUESTS: &str = "/rest/v1/rpc/client_requests";
pub(super) const ACCESS: &str = "/rest/v1/rpc/commercial_access";
pub(super) const PEOPLE: &str = "/rest/v1/rpc/commercial_people";
pub(super) const CONTRACTS: &str = "/rest/v1/rpc/contract_records";
pub(super) const STATUS: &str = "/rest/v1/rpc/set_contract_status";
pub(super) const ACK: &str = "/rest/v1/rpc/acknowledge_contract";
pub(super) const SPENDING: &str = "/rest/v1/rpc/client_spend_summary";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    #[serde(default)]
    p_all: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    p_contract_id: String,
    p_sha256: String,
    p_client_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    p_contract_id: String,
    p_status: String,
}
pub(super) struct Window {
    pub(super) offset: i64,
    pub(super) limit: i64,
    person: Option<String>,
    id_only: bool,
}
impl Window {
    pub(super) fn parse(
        raw: Option<&str>,
        order: Option<&str>,
        filter: Option<&str>,
    ) -> Option<Self> {
        let mut page = Self {
            offset: 0,
            limit: 1000,
            person: None,
            id_only: false,
        };
        let mut keys = BTreeSet::new();
        for (k, v) in form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
            if !keys.insert(k.clone()) {
                return None;
            }
            match k.as_ref() {
                "select" if filter == Some("id") && v == "id" => page.id_only = true,
                "order" if order == Some(v.as_ref()) => {}
                "offset" => page.offset = v.parse().ok()?,
                "limit" => page.limit = v.parse().ok()?,
                name if Some(name) == filter => {
                    let id = v.strip_prefix("eq.")?;
                    parse_uuid_bytes(id).ok()?;
                    page.person = Some(id.to_ascii_lowercase());
                }
                _ => return None,
            }
        }
        (page.offset >= 0 && (1..=1000).contains(&page.limit)).then_some(page)
    }
}
pub(super) enum Request {
    Requests(spending::Filter),
    Monthly(spending::Period, Window),
    Access,
    People(Window),
    Contracts(bool, Window),
    Set(Status),
    Acknowledge(Receipt),
    Spending,
}
impl Request {
    pub(super) fn parse(path: &str, body: &[u8], query: Option<&str>) -> Option<Self> {
        if matches!(path, ACCESS | PEOPLE | SPENDING) && !body.is_empty() {
            no_arguments(body)?
        }
        Some(match path {
            MONTHLY => Self::Monthly(
                arguments(body)?,
                Window::parse(
                    query,
                    Some("organisation_name.asc,organisation_id.asc,currency.asc,month_start.asc"),
                    None,
                )?,
            ),
            REQUESTS if query.is_none() => Self::Requests(arguments(body)?),
            ACCESS if query.is_none() => Self::Access,
            SPENDING if query.is_none() => Self::Spending,
            PEOPLE => Self::People(Window::parse(query, None, Some("id"))?),
            CONTRACTS => Self::Contracts(
                arguments::<Scope>(body)?.p_all,
                Window::parse(
                    query,
                    Some("created_at.desc,version.desc,id.asc"),
                    Some("user_id"),
                )?,
            ),
            STATUS if query.is_none() => Self::Set(arguments(body)?),
            ACK if query.is_none() => Self::Acknowledge(arguments(body)?),
            _ => return None,
        })
    }
    pub(super) fn operation(&self) -> (&'static str, bool) {
        match self {
            Self::Monthly(..) => ("/rpc/company_monthly_spending_window", false),
            Self::Requests(_) => ("/rpc/client_requests", false),
            Self::Access => ("/rpc/commercial_access", false),
            Self::People(_) => ("/rpc/commercial_people", false),
            Self::Contracts(..) => ("/rpc/contract_records", false),
            Self::Set(_) => ("/rpc/set_contract_status", true),
            Self::Acknowledge(_) => ("/rpc/acknowledge_contract", true),
            Self::Spending => ("/rpc/client_spend_summary", false),
        }
    }
    pub(super) async fn execute(self, db: &mut PgConnection) -> Result<Value> {
        match self {
            Self::Access => {
                let (manage, finance, lecturer): (bool, bool, bool) =
                    sqlx::query_as("select manage,finance,lecturer from private.commercial_scope")
                        .fetch_optional(db)
                        .await?
                        .ok_or(DENIED)?;
                Ok(
                    json!({"can_manage_contracts":manage,"can_manage_finance":finance,"can_submit_invoice":lecturer}),
                )
            }
            Self::People(page) => {
                let people=sqlx::query_as::<_,(String,String)>("select id::text,display_name from private.commercial_accounts
                    where ($1::text is null or id=$1::text::uuid) order by display_name,id limit $2 offset $3")
                    .bind(page.person).bind(page.limit).bind(page.offset).fetch_all(db).await?;
                Ok(Value::Array(
                    people
                        .into_iter()
                        .map(|(id, name)| {
                            if page.id_only {
                                json!({"id":id})
                            } else {
                                json!({"id":id,"display_name":name})
                            }
                        })
                        .collect(),
                ))
            }
            Self::Contracts(all, page) => contracts(db, all, page).await,
            Self::Set(status) => set_status(db, status).await,
            Self::Acknowledge(receipt) => acknowledge(db, receipt).await,
            Self::Monthly(period, page) => spending::monthly(db, period, page).await,
            Self::Requests(filter) => spending::requests(db, filter).await,
            Self::Spending => spending::summary(db).await,
        }
    }
}
async fn contracts(db: &mut PgConnection, all: bool, page: Window) -> Result<Value> {
    if all {
        let (manage, records): (bool, bool) =
            sqlx::query_as("select manage,records from private.commercial_scope")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        if !manage && !records {
            return Err(DENIED);
        }
    }
    let rows=sqlx::query("select c.id::text,c.user_id::text,c.user_name,c.title,c.kind::text,c.parent_contract_id::text,c.status::text,c.effective_from::text,
        c.expires_at::text,c.version,c.document_version_id::text,c.document_id::text,c.document_sha256 as sha256,c.acknowledged_at::text,c.created_at::text
        from private.commercial_contracts c where ($1 or c.user_id=auth.uid()) and ($2::text is null or c.user_id=$2::text::uuid)
        order by c.created_at desc,c.version desc,c.id limit $3 offset $4")
        .bind(all).bind(page.person).bind(page.limit).bind(page.offset).fetch_all(db).await?;
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let mut item = json!({"version":r.try_get::<i32,_>("version")?});
        for key in [
            "id",
            "user_id",
            "user_name",
            "title",
            "kind",
            "parent_contract_id",
            "status",
            "document_version_id",
            "document_id",
            "sha256",
        ] {
            item[key] = json!(r.try_get::<Option<&str>, _>(key)?);
        }
        for key in [
            "effective_from",
            "expires_at",
            "acknowledged_at",
            "created_at",
        ] {
            item[key] = json!(
                r.try_get::<Option<&str>, _>(key)?
                    .map(instant)
                    .transpose()?
            );
        }
        list.push(item)
    }
    Ok(Value::Array(list))
}
async fn audit(db: &mut PgConnection, id: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.commercial_activity(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(action).bind(id).bind(details.to_string()).execute(db).await?;
    Ok(())
}
async fn set_status(db: &mut PgConnection, args: Status) -> Result<Value> {
    let id = args.p_contract_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let status = args.p_status;
    if !matches!(status.as_str(), "active" | "expired") {
        return Err(BAD);
    }
    let (end,): (Option<String>,) = sqlx::query_as(
        "select expires_at::text from private.commercial_status where id=$1::text::uuid for update",
    )
    .bind(&id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let now = Timestamp::now();
    if status == "active"
        && end
            .as_deref()
            .map(stamp)
            .transpose()?
            .is_some_and(|t| t <= now)
    {
        return Err(BAD);
    }
    let result=sqlx::query("update private.commercial_status set status=$2,revoked_at=$3::text::timestamptz where id=$1::text::uuid")
        .bind(&id).bind(&status).bind((status=="expired").then(||utc(now))).execute(&mut *db).await?;
    if result.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(db, &id, "contract.status_changed", json!({"status":status})).await?;
    Ok(Value::Null)
}
async fn acknowledge(db: &mut PgConnection, args: Receipt) -> Result<Value> {
    let id = args.p_contract_id.to_ascii_lowercase();
    let client = args.p_client_id.to_ascii_lowercase();
    for key in [&id, &client] {
        parse_uuid_bytes(key).map_err(|_| BAD)?;
    }
    let version:i32=sqlx::query_scalar("select version from private.commercial_contracts
        where id=$1::text::uuid and user_id=auth.uid() and document_version_id is not null and document_sha256=$2")
        .bind(&id).bind(&args.p_sha256).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let matches=sqlx::query_as::<_,(String,String,String)>("select id::text,contract_id::text,document_sha256
        from private.commercial_receipts where client_id=$1::text::uuid or contract_id=$2::text::uuid")
        .bind(&client).bind(&id).fetch_all(&mut *db).await?;
    let mut previous = None;
    for (receipt, target, digest) in matches {
        if target != id || digest != args.p_sha256 {
            return Err(BAD);
        }
        previous = Some(receipt);
    }
    if let Some(key) = previous {
        return Ok(Value::String(key));
    }
    let key = sqlx::query_scalar(
        "insert into private.commercial_receipts(user_id,contract_id,client_id,document_sha256)
        values(auth.uid(),$1::text::uuid,$2::text::uuid,$3) returning id::text",
    )
    .bind(&id)
    .bind(client)
    .bind(args.p_sha256)
    .fetch_one(&mut *db)
    .await?;
    audit(
        db,
        &id,
        "contract.receipt_acknowledged",
        json!({"kind":"receipt_acknowledgement","version":version}),
    )
    .await?;
    Ok(Value::String(key))
}
