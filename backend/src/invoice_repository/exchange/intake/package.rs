use super::{BAD, Deserialize, Failure, Result, Schedule, Value, id, rules::Publication, time};
use serde_json::Number;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    format: String,
    version: u8,
    organisation_name: Option<String>,
    pub course: Course,
    pub run: Run,
    pub offer: Offer,
    #[serde(default)]
    pub materials: Vec<super::materials::Material>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Course {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub syllabus: String,
    #[serde(default)]
    pub prerequisites: String,
    #[serde(default)]
    pub exam_required: bool,
    #[serde(default)]
    pub topics: Vec<Topic>,
    pub planning_budget: Option<Budget>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Topic {
    pub kind: String,
    pub label_de: String,
    pub label_en: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Budget {
    pub currency: String,
    pub amount: Number,
    pub rate_unit: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub time_zone: String,
    pub delivery_type: String,
    #[serde(default)]
    pub venue: String,
    pub teaching_language: Option<String>,
    pub exam_required: Option<bool>,
    pub sessions: Vec<Value>,
    pub delivery: Option<super::delivery::Delivery>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignee {
    pub display_name: String,
    pub account_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    pub linked_course: bool,
    audience: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub terms: Option<String>,
    pub topics: Option<Vec<Topic>>,
    pub location: Option<String>,
    pub claim_deadline: Option<String>,
    #[serde(default)]
    requires_contract: bool,
    #[serde(deserialize_with = "publication")]
    pub publication: Publication,
    pub assignee: Assignee,
    pub internal_customer_price: Number,
    pub existing_job_id: Option<String>,
    pricing: Option<Value>,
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
            let amount = crate::dashboard::cents(&b.amount).map_err(|_| BAD)?;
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
