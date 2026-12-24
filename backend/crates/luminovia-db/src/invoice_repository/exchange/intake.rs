//! Confirmed company assignments. All writes, including the price and the
//! retry receipt, are committed together, never as independent HTTP requests.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, Schedule, arguments, parse_uuid_bytes, stamp,
    time, title,
};
use crate::invoice_repository::canonical::CourseDigest;
use luminovia_domain::course_price_import::{
    self as rules, ExistingJobStatus, ExistingTarget, ImportDecision,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

pub(crate) mod delivery;
mod eligibility;
mod filled_job_dao;
pub use filled_job_dao::{filled_job_activity_hooks, filled_job_statement};
pub(crate) mod materials;
mod materials_dao;
pub(crate) mod package {
    use super::{BAD, Deserialize, Failure, Result, Schedule, Value, id, rules::Publication, time};
    use serde_json::Number;

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonPackage"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Package {
        format: String,
        version: u8,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        organisation_name: Option<String>,
        pub course: Course,
        pub run: Run,
        pub offer: Offer,
        #[serde(default)]
        #[cfg_attr(
            feature = "ts-bindings",
            ts(as = "Option<Vec<super::materials::Material>>", optional)
        )]
        pub materials: Vec<super::materials::Material>,
    }

    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonCourse"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Course {
        pub title: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
        pub description: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
        pub syllabus: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
        pub prerequisites: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        pub exam_required: bool,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Vec<Topic>>", optional))]
        pub topics: Vec<Topic>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub planning_budget: Option<Budget>,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonTopic"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Topic {
        pub kind: String,
        pub label_de: String,
        pub label_en: String,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonBudget"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Budget {
        pub currency: String,
        #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
        pub amount: Number,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub rate_unit: Option<String>,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonRun"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Run {
        pub time_zone: String,
        pub delivery_type: String,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
        pub venue: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub teaching_language: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub exam_required: Option<bool>,
        #[cfg_attr(
            feature = "ts-bindings",
            ts(type = "Array<{ starts_at: string; ends_at: string }>")
        )]
        pub sessions: Vec<Value>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub delivery: Option<super::delivery::Delivery>,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonAssignee"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Assignee {
        pub display_name: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub account_id: Option<String>,
    }
    #[derive(Deserialize)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    #[cfg_attr(feature = "ts-bindings", ts(rename = "CourseJsonOffer"))]
    #[serde(deny_unknown_fields)]
    pub(crate) struct Offer {
        pub linked_course: bool,
        audience: String,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub title: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub description: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub terms: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub topics: Option<Vec<Topic>>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub location: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub claim_deadline: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
        requires_contract: bool,
        #[serde(deserialize_with = "publication")]
        #[cfg_attr(feature = "ts-bindings", ts(type = "'published' | 'recorded'"))]
        pub publication: Publication,
        pub assignee: Assignee,
        #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
        pub internal_customer_price: Number,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pub existing_job_id: Option<String>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        pricing: Option<Value>,
        #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
        training_components: Option<Value>,
    }
    fn publication<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Publication, D::Error> {
        match String::deserialize(d)?.as_str() {
            "published" => Ok(Publication::Published),
            "recorded" => Ok(Publication::Recorded),
            _ => Err(serde::de::Error::custom("Expected a confirmed assignment")),
        }
    }
    fn valid(s: &str, limit: usize) -> bool {
        !s.trim().is_empty() && s.trim().chars().count() <= limit
    }
    impl Package {
        pub fn job_title(&self) -> &str {
            self.offer
                .title
                .as_deref()
                .unwrap_or(&self.course.title)
                .trim()
        }
        pub fn validate(&self, slots: &Schedule) -> Result<()> {
            let (course, run, offer) = (&self.course, &self.run, &self.offer);
            if self.format != "luminovia.course"
                || self.version != 1
                || self
                    .organisation_name
                    .as_deref()
                    .is_some_and(|s| !valid(s, 200))
                || !valid(&course.title, 200)
                || course.description.chars().count() > 12000
                || course.syllabus.chars().count() > 30000
                || course.prerequisites.chars().count() > 8000
                || !valid(self.job_title(), 200)
                || offer
                    .description
                    .as_ref()
                    .is_some_and(|v| v.chars().count() > 12000)
                || !valid(&offer.assignee.display_name, 200)
                || offer.audience != "company"
                || !offer.linked_course
                || offer.requires_contract
                || offer.pricing.is_some()
                || offer.training_components.is_some()
                || self.materials.len() > 10
            {
                return Err(BAD);
            }
            if let Some(selected) = &offer.existing_job_id {
                id(selected)?;
            }
            if let Some(account) = &offer.assignee.account_id {
                id(account)?;
            }
            if offer
                .terms
                .as_deref()
                .is_some_and(|s| s.trim().is_empty() || s.chars().count() > 12000)
                || (offer.publication == Publication::Recorded && offer.terms.is_none())
            {
                return Err(Failure::Invalid("course_json_recorded_terms_invalid"));
            }
            if slots.is_empty()
                || slots.windows(2).any(|s| s[0].1 > s[1].0)
                || run.time_zone.len() > 100
                || jiff::tz::TimeZone::get(&run.time_zone).is_err()
                || !matches!(run.delivery_type.as_str(), "online" | "onsite")
                || !matches!(run.teaching_language.as_deref(), None | Some("de" | "en"))
            {
                return Err(Failure::Invalid("course_json_offer_schedule_invalid"));
            }
            if (!run.venue.is_empty() && !super::super::portable::location(&run.venue))
                || offer.location.as_deref().is_some_and(|s| {
                    run.delivery_type != "onsite" || !super::super::portable::location(s)
                })
            {
                return Err(Failure::Invalid("course_json_offer_location_invalid"));
            }
            if let Some(deadline) = &offer.claim_deadline {
                time(deadline)?;
            }
            if let Some(b) = &course.planning_budget {
                let amount = luminovia_domain::dashboard::cents(&b.amount).map_err(|_| BAD)?;
                if !(1..=999_999_999_999).contains(&amount)
                    || !matches!(b.currency.as_str(), "EUR" | "AUD" | "USD" | "CHF")
                    || !matches!(
                        b.rate_unit.as_deref(),
                        None | Some("fixed_total" | "per_day" | "per_hour" | "per_teaching_unit")
                    )
                {
                    return Err(BAD);
                }
            }
            for list in [Some(&course.topics), offer.topics.as_ref()]
                .into_iter()
                .flatten()
            {
                if list.len() > 50
                    || list.iter().any(|t| {
                        !valid(&t.kind, 80) || !valid(&t.label_de, 200) || !valid(&t.label_en, 200)
                    })
                {
                    return Err(BAD);
                }
            }
            Ok(())
        }
    }
}
mod staffing_dao;
mod targets;
mod targets_dao;
mod write;
use package::Package;
pub use write::import_template_activity_hooks;
pub const IMPORT: &str = "/rest/v1/rpc/import_course_json";
pub const IMPORT_BATCH: &str = "/rest/v1/rpc/import_course_json_batch_item";
pub const IMPORT_ROUTES: &[&str] = &[IMPORT, IMPORT_BATCH];

#[derive(Debug)]
pub enum Failure {
    Storage(ReadError),
    Denied(&'static str),
    Invalid(&'static str),
    Ineligible(&'static str),
    Conflict(&'static str),
    Gone,
}
const BAD: Failure = Failure::Invalid("course_json_internal_price_invalid");
const MATCH: Failure = Failure::Conflict("course_json_existing_match");
const CHANGED: Failure =
    Failure::Conflict("Course exchange request changed or is no longer available");
const DENIED: Failure = Failure::Storage(ReadError::Denied);
type Result<T> = std::result::Result<T, Failure>;
impl From<ReadError> for Failure {
    fn from(e: ReadError) -> Self {
        Self::Storage(e)
    }
}
impl Failure {
    pub(in crate::invoice_repository) fn topics(error: ReadError) -> Self {
        match error {
            ReadError::BadRequest => Self::Invalid("course_json_offer_topics_unresolved"),
            ReadError::Denied => Self::Denied("course_json_topics"),
            other => Self::Storage(other),
        }
    }

    // Expose only the step, never account data, file IDs or database messages.
    pub(in crate::invoice_repository) fn at_step(
        step: &'static str,
    ) -> impl FnOnce(ReadError) -> Self {
        move |error| match error {
            ReadError::Denied => Self::Denied(step),
            ReadError::BadRequest => Self::Invalid(match step {
                "course_json_course" => "course_json_course_invalid",
                "course_json_offer" => "course_json_offer_invalid",
                "course_json_material" => "course_json_material_invalid",
                _ => "course_json_package_invalid",
            }),
            other => Self::Storage(other),
        }
    }
}
impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        match e.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("23P01") => Self::Ineligible("conflict"),
            _ => Self::Storage(e.into()),
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ImportCourseJsonInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Args {
    p_request_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_organisation_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(type = "CourseJsonPackage"))]
    p_payload: Value,
    p_publish: bool,
    #[serde(default, deserialize_with = "required_bool")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_create_copy: Option<bool>,
}
fn required_bool<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}
struct Import {
    request: String,
    company: String,
    digest: CourseDigest,
    copy: Option<bool>,
    data: Package,
    slots: Schedule,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}

impl Import {
    fn parse(path: &str, args: Args) -> Result<Self> {
        if !args.p_publish
            || !IMPORT_ROUTES.contains(&path)
            || (path == IMPORT_BATCH) != args.p_create_copy.is_some()
        {
            return Err(BAD);
        }
        let request = id(&args.p_request_id)?;
        let company = id(args.p_organisation_id.as_deref().ok_or(BAD)?)?;
        let digest = CourseDigest::management(
            Some(&company),
            true,
            &args.p_payload,
            args.p_create_copy == Some(true),
        )
        .map_err(|_| BAD)?;
        let slots = super::schedule(&args.p_payload["run"]["sessions"], true)?;
        let data: Package = serde_json::from_value(args.p_payload).map_err(|_| BAD)?;
        data.validate(&slots)?;
        let result = Self {
            request,
            company,
            digest,
            copy: args.p_create_copy,
            data,
            slots,
        };
        if result.copy == Some(true) && result.data.offer.existing_job_id.is_some() {
            return Err(BAD);
        }
        Ok(result)
    }

    fn decide(&self, existing: Option<ExistingTarget>) -> Result<ImportDecision> {
        use rules::*;
        let offer = &self.data.offer;
        let explicit = offer.existing_job_id.is_some();
        let token = offer.internal_customer_price.to_string();
        decide_import(ImportInput {
            command: match self.copy {
                None => ImportCommand::Single,
                Some(v) => ImportCommand::Batch {
                    create_copy: Property::Value(v),
                },
            },
            price: Property::Value(PriceValue::NumberToken(&token)),
            publish: true,
            linked_course: offer.linked_course,
            audience: Audience::Company,
            publication: offer.publication,
            assignee_is_object: true,
            pricing: Property::Missing,
            training_components: Property::Missing,
            // Called only within the restricted command session.
            permissions: Permissions {
                finance_manage: true,
                finance_gross_read: true,
            },
            matches: match (existing, explicit) {
                (None, _) => CandidateMatches::None,
                (_, true) => CandidateMatches::IncludesSelectedJob,
                _ => CandidateMatches::SingleJob,
            },
            selection: if explicit {
                TargetSelection::Explicit
            } else {
                TargetSelection::Automatic
            },
            existing_target: existing,
            materials_are_empty: self.data.materials.is_empty(),
        })
        .map_err(|e| match e {
            ImportError::MissingPermission => DENIED,
            ImportError::ExistingMatchConflict => MATCH,
            _ => BAD,
        })
    }

    async fn execute(&self, db: &mut PgConnection) -> Result<Value> {
        let allowed: bool = crate::invoice_repository::projection_dao::import_writer()
            .scalar_one(&mut *db)
            .await?;
        if !allowed {
            return Err(DENIED);
        }
        crate::invoice_repository::context_dao::Lock::actor(
            "course-json:",
            format!(":{}", self.request),
        )
        .acquire(&mut *db)
        .await?;
        if let Some(result) = self.receipt(db).await? {
            return Ok(result);
        }
        let company: String =
            crate::invoice_repository::projection_dao::import_companies_for_id(&self.company)
                .scalar_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        let teacher = self.teacher(db).await?;
        let now = jiff::Timestamp::now().as_microsecond();
        let (target, decision) = if let Some(found) = self.candidate(db, &teacher).await? {
            let facts = self.existing(db, &found, &teacher, now).await?;
            (found, self.decide(Some(facts))?)
        } else {
            let decision = self.decide(None)?;
            let target = self.create(db, &company, &teacher, now).await?;
            (target, decision)
        };
        let cents = match decision {
            ImportDecision::PriceExisting { amount_cents }
            | ImportDecision::AssignAndPriceExisting { amount_cents }
            | ImportDecision::CreateAndPrice { amount_cents, .. } => amount_cents,
            ImportDecision::Unpriced => return Err(BAD),
        };
        crate::invoice_repository::pricing::import_revenue(db, &target.job, cents)
            .await
            .map_err(|e| match e {
                ReadError::Conflict => Failure::Conflict("internal_course_price_conflict"),
                _ => Failure::Storage(e),
            })?;
        crate::invoice_repository::insert_dao::import_receipts(
            &mut *db,
            &self.request,
            self.digest.bytes(),
            &target.template,
            &target.run,
            &target.job,
        )
        .await?;
        let result = target.response();
        let mut detail = result.clone();
        detail["file_count"] = json!(self.data.materials.len());
        write::audit(db, "course.json.imported", &target.job, detail).await?;
        Ok(result)
    }
}
impl InvoiceRepository {
    pub async fn import_company(
        &self,
        session: InvoiceSession,
        path: &str,
        body: &[u8],
    ) -> Result<Vec<u8>> {
        let mut args: Args = arguments(body).ok_or(ReadError::BadRequest)?;
        if !IMPORT_ROUTES.contains(&path) || (path == IMPORT_BATCH) != args.p_create_copy.is_some()
        {
            return Err(ReadError::BadRequest.into());
        }
        let key = id(&args.p_request_id)?;
        let company = args.p_organisation_id.as_deref().map(id).transpose()?;
        let request = if args.p_payload["offer"]
            .get("internal_customer_price")
            .is_some()
        {
            Some(Import::parse(
                path,
                Args {
                    p_request_id: key.clone(),
                    p_organisation_id: company.clone(),
                    p_publish: args.p_publish,
                    p_create_copy: args.p_create_copy,
                    p_payload: args.p_payload.take(),
                },
            )?)
        } else {
            None
        };
        let route = if request.is_none() {
            // Select the same restricted command views as a course-package
            // plan. The submitted payload cannot select a different operation.
            "/rpc/platform_json_plan"
        } else if path == IMPORT {
            "/rpc/import_course_json"
        } else {
            "/rpc/import_course_json_batch_item"
        };
        // A concurrent receipt or scheduling change invalidates a serializable
        // snapshot. Re-read everything up to three attempts with the original idempotency key.
        for attempt in 0..super::super::SERIALIZABLE_RETRY_ATTEMPTS {
            let mut tx = self.transaction(&session, false, route, true).await?;
            let outcome = if let Some(request) = &request {
                request.execute(&mut tx).await
            } else {
                crate::invoice_repository::plan::exchange_item(
                    &mut tx,
                    company.as_deref(),
                    &key,
                    args.p_publish,
                    &args.p_payload,
                    args.p_create_copy,
                )
                .await
            };
            let result = match outcome {
                Ok(data) => tx.commit().await.map(|_| data).map_err(Failure::from),
                Err(e) => {
                    tx.rollback().await?;
                    Err(e)
                }
            };
            match result {
                Err(Failure::Storage(error))
                    if super::super::should_retry_conflict(error, attempt) =>
                {
                    continue;
                }
                other => return serde_json::to_vec(&other?).map_err(|_| BAD),
            }
        }
        Err(MATCH)
    }
}
pub(in crate::invoice_repository) async fn plan_price(
    db: &mut PgConnection,
    args: Value,
) -> std::result::Result<Value, ReadError> {
    let input = serde_json::from_value(args).map_err(|_| ReadError::BadRequest)?;
    let map = |e: Failure| match e {
        Failure::Storage(x) => x,
        Failure::Conflict(_) | Failure::Gone => ReadError::Conflict,
        _ => ReadError::BadRequest,
    };
    Import::parse(IMPORT, input)
        .map_err(map)?
        .execute(db)
        .await
        .map_err(map)
}
