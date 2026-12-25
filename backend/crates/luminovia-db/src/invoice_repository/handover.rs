//! Contact reassignment uses the isolated plan login. Both information
//! queries use the normal reader and never see a deletion capability.
mod dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments,
    deletion_review::handoff,
    parse_uuid_bytes,
    period::{bounded, stamp},
    pricing::money,
    records::cents,
};
use jiff::{civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const REASSIGN: &str = "/rest/v1/rpc/reassign_organisation_contact";
const DOWNLOAD: &str = "/rest/v1/rpc/organisation_contract_download";
const MONTHLY: &str = "/rest/v1/rpc/company_monthly_accepted_spending";
pub const HANDOVER_ROUTES: &[&str] = &[REASSIGN, DOWNLOAD, MONTHLY];
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReassignOrganisationContactInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Transfer {
    p_plan_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_replacement_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "OrganisationContractDownloadInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    p_organisation_id: String,
    p_document_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CompanyMonthlyAcceptedSpendingInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_organisation_id: Option<String>,
}
enum Action {
    Reassign(Transfer),
    Download(Document),
    Monthly(Company),
}
pub struct HandoverRequest(Action);
impl HandoverRequest {
    pub(super) fn requires_write(path: &str) -> bool {
        path == REASSIGN
    }
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        let body = if body.is_empty() {
            b"{}".as_slice()
        } else {
            body
        };
        Some(Self(match path {
            REASSIGN => Action::Reassign(arguments(body)?),
            DOWNLOAD => Action::Download(arguments(body)?),
            MONTHLY => Action::Monthly(arguments(body)?),
            _ => return None,
        }))
    }
}
impl InvoiceRepository {
    pub async fn handover(
        &self,
        session: InvoiceSession,
        request: HandoverRequest,
    ) -> Result<Vec<u8>> {
        let mut tx = match &request.0 {
            Action::Reassign(_) => {
                self.deletion_transaction(&session, "/rpc/reassign_organisation_contact")
                    .await?
            }
            Action::Download(_) => {
                self.transaction(
                    &session,
                    false,
                    "/rpc/organisation_contract_download",
                    false,
                )
                .await?
            }
            Action::Monthly(_) => {
                self.transaction(
                    &session,
                    false,
                    "/rpc/company_monthly_accepted_spending",
                    false,
                )
                .await?
            }
        };
        let result = match request.0 {
            Action::Reassign(p) => {
                handoff::run(&mut tx, &p.p_plan_id, p.p_replacement_id.as_deref()).await?
            }
            Action::Download(p) => download(&mut tx, p).await?,
            Action::Monthly(p) => monthly(&mut tx, p).await?,
        };
        let out = serde_json::to_vec(&result).map_err(|_| INVALID)?;
        tx.commit().await?;
        Ok(out)
    }
}
async fn download(db: &mut PgConnection, p: Document) -> Result<Value> {
    parse_uuid_bytes(&p.p_organisation_id).map_err(|_| BAD)?;
    parse_uuid_bytes(&p.p_document_id).map_err(|_| BAD)?;
    local_context!(&mut *db,
        "handover_org" => &p.p_organisation_id,
        "handover_doc" => &p.p_document_id,
    )
    .await?;
    crate::invoice_repository::row_dao::handover_contract_access()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let Some((id, version, hash, name)) =
        crate::invoice_repository::projection_dao::handover_download()
            .record_optional::<(String, String, String, String)>(db)
            .await?
    else {
        return Ok(Value::Null);
    };
    Ok(json!({"document_id":id,"version_id":version,"sha256":hash,"file_name":name}))
}
struct Months {
    zone: TimeZone,
    totals: BTreeMap<(String, Date), (i128, usize)>,
}
async fn monthly(db: &mut PgConnection, p: Company) -> Result<Value> {
    if let Some(key) = p.p_organisation_id.as_deref() {
        parse_uuid_bytes(key).map_err(|_| BAD)?;
    }
    let members =
        bounded(dao::members(db, p.p_organisation_id.as_deref(), MAX_PAYMENTS as u64 + 1).await?)?;
    if members.is_empty() {
        return Err(DENIED);
    }
    let mut groups = BTreeMap::new();
    for (key, _, zone) in &members {
        groups.insert(
            key.as_str(),
            Months {
                zone: TimeZone::get(zone).map_err(|_| INVALID)?,
                totals: BTreeMap::new(),
            },
        );
    }
    // This is the entire accepted ledger, including historical claims. The
    // rolling twelve-month report deliberately uses a different date window.
    let rows = bounded(
        crate::invoice_repository::projection_dao::spend_ledger_bounded_by_organisation_id(
            &groups.keys().copied().collect::<Vec<_>>(),
        )
        .row_all(db)
        .await?,
    )?;
    for row in rows {
        let group = groups
            .get_mut(row.try_get::<&str, _>("organisation_id")?)
            .ok_or(DENIED)?;
        let month = group
            .zone
            .to_datetime(stamp(row.try_get("accepted_at")?)?)
            .date()
            .first_of_month();
        let bucket = group
            .totals
            .entry((row.try_get("currency")?, month))
            .or_default();
        bucket.0 += i128::from(cents(row.try_get("gross_total_amount")?)?);
        bucket.1 += 1;
    }
    let mut output = Vec::new();
    for (key, name, zone) in &members {
        let group = groups.remove(key.as_str()).ok_or(INVALID)?;
        for ((currency, start), (amount, count)) in group.totals {
            output.push(json!({"organisation_id":key,"organisation_name":name,"time_zone":zone,"currency":currency,
 "month_start":start.to_string(),"gross_amount":money(amount)?,"claim_count":count}));
        }
    }
    Ok(Value::Array(output))
}
