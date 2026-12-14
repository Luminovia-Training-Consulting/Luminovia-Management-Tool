//! Scoped deletion review plans. The accounts worker owns physical removal.
//! Never execute predicates read back from plans. Reconstruct them from the
//! authenticated actor, validated UUIDs, fixed selectors and catalogue keys.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
mod authority;
mod catalog;
mod confirm;
mod connection;
mod entities;
pub(super) mod handoff;
mod other;
pub(super) mod platform;
mod remaining;
pub mod removal;
mod scope;
mod snapshot;
use catalog::Catalog;
use scope::Scope;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const CHANGED: ReadError = ReadError::Conflict;
const LIMIT: usize = 50000;
const BYTES: usize = 8 * 1024 * 1024;
pub const DELETION_REVIEW_ROUTES: &[&str] = &[
    "/rest/v1/rpc/company_jobs_for_deletion",
    "/rest/v1/rpc/preview_course_deletions",
];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    p_ids: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    p_kind: String,
    p_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    p_plan_id: String,
    p_request_id: String,
    p_confirmation: String,
}
enum Action {
    Jobs,
    Batch(Selection),
    Preview(Target),
    Confirm(Confirmation),
}
pub struct DeletionReviewRequest(Action, Option<String>);
impl DeletionReviewRequest {
    pub(super) fn requires_write(path: &str) -> bool {
        path == "/rest/v1/rpc/preview_course_deletions"
    }
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        Some(Self(
            match path.strip_prefix("/rest/v1/rpc/")? {
                "company_jobs_for_deletion" => {
                    if !body.is_empty() {
                        arguments::<Empty>(body)?;
                    }
                    Action::Jobs
                }
                "preview_course_deletions" => Action::Batch(arguments(body)?),
                "deletion_preview" => Action::Preview(arguments(body)?),
                "deletion_confirm" => Action::Confirm(arguments(body)?),
                _ => return None,
            },
            None,
        ))
    }

    /// The private worker can only confirm kinds its executor supports.
    pub fn for_removal(mut self, installation: &str) -> Result<Self> {
        match &self.0 {
            Action::Preview(target) if removal::supports(&target.p_kind) => {}
            Action::Confirm(_) => {}
            _ => return Err(DENIED),
        }
        self.1 = Some(uuid(installation)?);
        Ok(self)
    }
}

fn uuid(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn checked<T>(v: Vec<T>) -> Result<Vec<T>> {
    if v.len() > LIMIT {
        Err(ReadError::TooLarge)
    } else {
        Ok(v)
    }
}

impl InvoiceRepository {
    pub async fn deletion_review(
        &self,
        session: InvoiceSession,
        request: DeletionReviewRequest,
    ) -> Result<Vec<u8>> {
        let path = match &request.0 {
            Action::Jobs => "/rpc/company_jobs_for_deletion",
            Action::Batch(_) => "/rpc/preview_course_deletions",
            Action::Preview(_) => "/rpc/deletion_preview",
            Action::Confirm(_) => "/rpc/deletion_confirm",
        };
        // Probe the separate identity service without holding SQL locks.
        // Never consult it for another actor's plan or an unrelated operation.
        if matches!(&request.0, Action::Preview(t) if t.p_kind == "account")
            && (request.1.is_none() || !removal::supports("account"))
        {
            return Err(DENIED);
        }
        if request.1.is_some() && removal::supports("account") {
            let account = match &request.0 {
                Action::Preview(target) => target.p_kind == "account",
                Action::Confirm(input) => {
                    let mut lookup = self.deletion_transaction(&session, path).await?;
                    let found = sqlx::query("select 1 from private.deletion_plans
                        where id=$1::text::uuid and actor_id=auth.uid() and kind='account'
                        and not exists(select from private.deletion_operations o where o.plan_id=$1::text::uuid)")
                        .bind(uuid(&input.p_plan_id)?)
                        .fetch_optional(&mut *lookup)
                        .await?
                        .is_some();
                    lookup.commit().await?;
                    found
                }
                _ => false,
            };
            if account {
                removal::account::precheck().await?;
            }
        }
        let mut db = if matches!(&request.0, Action::Jobs) {
            self.transaction(&session, false, path, false).await?
        } else {
            self.deletion_transaction(&session, path).await?
        };
        if let Some(installation) = &request.1 {
            let pinned: bool = sqlx::query_scalar(
                "select exists(select from private.installation_identity
                where singleton and edition='internal' and installation_id=$1::text::uuid)",
            )
            .bind(installation)
            .fetch_one(&mut *db)
            .await?;
            if !pinned {
                return Err(DENIED);
            }
        }
        let data = match request.0 {
            Action::Jobs => {
                let rows=sqlx::query_as::<_,(String,String,String,String)>("select id::text,title,organisation_id::text,organisation_name from private.deletion_company_jobs order by created_at desc,id limit 500").fetch_all(&mut *db).await?;
                Value::Array(rows.into_iter().map(|(id,title,org,name)|json!({"id":id,"title":title,"organisation_id":org,"organisation_name":name,"can_delete":true})).collect())
            }
            Action::Confirm(input) => confirm::scoped(&mut db, input, request.1.is_some()).await?,
            Action::Preview(input) => {
                let cat = Catalog::load(&mut db).await?;
                preview(&mut db, &cat, &input.p_kind, &uuid(&input.p_id)?)
                    .await?
                    .ok_or(DENIED)?
            }
            Action::Batch(input) => {
                if !(1..=10).contains(&input.p_ids.len()) {
                    return Err(BAD);
                }
                let mut seen = BTreeSet::new();
                let cat = Catalog::load(&mut db).await?;
                let mut plans = Vec::new();
                for target in input.p_ids {
                    let id = uuid(&target)?;
                    if !seen.insert(id.clone()) {
                        return Err(BAD);
                    }
                    plans.push(
                        preview(&mut db, &cat, "course_run", &id)
                            .await?
                            .unwrap_or(Value::Null),
                    );
                }
                Value::Array(plans)
            }
        };
        let out = serde_json::to_vec(&data).map_err(|_| INVALID)?;
        if out.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        db.commit().await?;
        Ok(out)
    }
}

async fn preview(
    db: &mut PgConnection,
    cat: &Catalog,
    kind: &str,
    id: &str,
) -> Result<Option<Value>> {
    let Some(actor) = authority::authorize(db, kind, id).await? else {
        return Ok(None);
    };
    let scope = Scope::build(db, cat, &actor, kind, id).await?;
    let snapshot = review(db, cat, &scope, kind, id, &actor).await?;
    let blockers = snapshot["blockers"].as_array().ok_or(INVALID)?;
    let (plan, expires) = sqlx::query_as::<_, (String, String)>(
        "insert into private.deletion_plans(actor_id,kind,target_id,snapshot)
 values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb) returning id::text,expires_at::text",
    )
    .bind(kind)
    .bind(id)
    .bind(snapshot.to_string())
    .fetch_one(&mut *db)
    .await?;
    let label = actor
        .label
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{kind} {id}"));
    let mut result = json!({"plan_id":plan,"kind":kind,"id":id,"label":label,"counts":snapshot["counts"],"blockers":blockers,"can_confirm":blockers.is_empty(),"expires_at":instant(&expires)?});
    if kind == "organisation_contact" {
        let extra = entities::preview(db, id, &snapshot).await?;
        if let Some(value) = extra.get("contact_reassignment") {
            result["contact_reassignment"] = value.clone();
        }
    }
    if kind == "course_run" && !blockers.is_empty() {
        let tickets = if actor.has("support.manage") {
            sqlx::query_scalar::<_,String>("select id::text from private.support_tickets where course_run_id=$1::text::uuid order by id limit 5").bind(id).fetch_all(&mut *db).await?
        } else {
            vec![]
        };
        let enquiry = if actor.has("organisations.manage") {
            sqlx::query_scalar::<_, String>(
                "select id::text from private.website_enquiries where course_run_id=$1::text::uuid",
            )
            .bind(id)
            .fetch_optional(db)
            .await?
        } else {
            None
        };
        if !tickets.is_empty() || enquiry.is_some() {
            result["course_reference_links"] =
                json!({"support_ticket_ids":tickets,"enquiry_id":enquiry});
        }
    }
    Ok(Some(result))
}

fn root(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "course_run" => "public.course_runs",
        "job" => "public.jobs",
        "personal_event" => "public.personal_events",
        "availability" => "public.lecturer_availability",
        "global_event" => "public.global_events",
        "topic" => "public.topics",
        "announcement" => "private.portal_announcements",
        "organisation" => "public.organisations",
        "organisation_contact" => "public.organisation_contacts",
        "course_template" => "public.course_templates",
        _ => return Err(DENIED),
    })
}
// The worker separately allowlists the subset that has an execution adapter.
fn review_root(kind: &str) -> Result<&'static str> {
    match kind {
        "account" => Ok("public.profiles"),
        "document" => Ok("public.documents"),
        _ => remaining::root(kind).map_or_else(|| root(kind), Ok),
    }
}
async fn review(
    db: &mut PgConnection,
    cat: &Catalog,
    scope: &Scope,
    kind: &str,
    id: &str,
    actor: &authority::Actor,
) -> Result<Value> {
    if scope.selector("public.invoices").is_some() && !actor.has("finance.manage") {
        return Err(DENIED);
    }
    if kind != "payment" {
        scope.preserve_payments(cat)?;
    }
    let mut snapshot = if matches!(kind, "account" | "document") {
        snapshot::review_other(db, cat, scope).await?
    } else if remaining::root(kind).is_some() {
        snapshot::review_remaining(db, cat, scope).await?
    } else {
        snapshot::review(db, cat, scope).await?
    };
    if kind == "payment" {
        snapshot["blockers"]
            .as_array_mut()
            .ok_or(INVALID)?
            .push(json!({"code":"referenced","kind":"protected_payment_history","count":1}));
    }
    if kind == "account" {
        other::extend(db, id, &mut snapshot).await?;
        removal::account::extend(db, id, scope, &mut snapshot).await?;
    }
    if snapshot["counts"][review_root(kind)?]
        .as_u64()
        .unwrap_or_default()
        == 0
    {
        return Err(CHANGED);
    }
    if kind == "organisation_contact" {
        entities::extend(db, id, &mut snapshot).await?;
    }
    Ok(snapshot)
}
