//! The copy preview's revision covers these exact fields. A newly added
//! storage column must not silently change a pending copy or expose a secret.
use super::*;
use serde::Serialize;
use serde_json::Number;

#[derive(Serialize)]
struct Template {
    id: String,
    title: String,
    description: String,
    created_at: String,
    syllabus: String,
    prerequisites: String,
    archived_at: Option<String>,
    building_block_id: Option<String>,
    building_block_source_id: Option<String>,
    owner_organisation_id: Option<String>,
    exam_required: bool,
}

pub(super) async fn template(db: &mut PgConnection) -> Result<Value> {
    let row = sqlx::query(
        "select id::text,title,description,created_at::text,syllabus,prerequisites,
         archived_at::text,building_block_id::text,building_block_source_id::text,
         owner_organisation_id::text,exam_required from private.copy_template",
    )
    .fetch_one(db)
    .await?;
    let source = Template {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        created_at: instant(row.try_get("created_at")?)?,
        syllabus: row.try_get("syllabus")?,
        prerequisites: row.try_get("prerequisites")?,
        archived_at: row
            .try_get::<Option<&str>, _>("archived_at")?
            .map(instant)
            .transpose()?,
        building_block_id: row.try_get("building_block_id")?,
        building_block_source_id: row.try_get("building_block_source_id")?,
        owner_organisation_id: row.try_get("owner_organisation_id")?,
        exam_required: row.try_get("exam_required")?,
    };
    serde_json::to_value(source).map_err(|_| INVALID)
}

#[derive(Serialize)]
struct Offer {
    title: String,
    currency: String,
    gross_amount: Number,
    gross_total_amount: Number,
    rate_unit: String,
    platform_percent: Option<Number>,
    capacity: i32,
    requires_contract: bool,
    components: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    platform_share_per_teaching_day: Option<Number>,
}

#[derive(Serialize)]
struct Requirements {
    qualification_topics: Vec<String>,
    teaching_languages: Vec<String>,
    document_evidence_required: bool,
}

// Parse NUMERIC(12,2) and NUMERIC(5,2) text exactly as the former JSON
// envelope did. No float arithmetic or conversion to a quoted price.
fn decimal(raw: &str) -> Result<Number> {
    serde_json::from_str(raw).map_err(|_| INVALID)
}

pub(super) async fn offer(
    db: &mut PgConnection,
    key: &str,
    include_requirements: bool,
) -> Result<(Value, Value)> {
    let row = sqlx::query(
        "select title,currency,gross_amount::text,gross_total_amount::text,rate_unit,
         platform_percent::text,capacity,requires_contract,components::text,
         platform_share_per_teaching_day::text,qualification_topics::text[],
         teaching_languages,document_evidence_required
         from private.copy_offers where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let offer = Offer {
        title: row.try_get("title")?,
        currency: row.try_get("currency")?,
        gross_amount: decimal(row.try_get("gross_amount")?)?,
        gross_total_amount: decimal(row.try_get("gross_total_amount")?)?,
        rate_unit: row.try_get("rate_unit")?,
        platform_percent: row
            .try_get::<Option<&str>, _>("platform_percent")?
            .map(decimal)
            .transpose()?,
        capacity: row.try_get("capacity")?,
        requires_contract: row.try_get("requires_contract")?,
        components: row
            .try_get::<Option<String>, _>("components")?
            .map(decode)
            .transpose()?,
        platform_share_per_teaching_day: row
            .try_get::<Option<&str>, _>("platform_share_per_teaching_day")?
            .map(decimal)
            .transpose()?,
    };
    // All three requirement fields are NOT NULL in storage. A NULL evidence
    // flag signals the absent side of the left join; false is a valid row.
    let requirements = match row.try_get::<Option<bool>, _>("document_evidence_required")? {
        Some(document_evidence_required) if include_requirements => Some(Requirements {
            qualification_topics: row.try_get("qualification_topics")?,
            teaching_languages: row.try_get("teaching_languages")?,
            document_evidence_required,
        }),
        _ => None,
    };
    Ok((
        serde_json::to_value(offer).map_err(|_| INVALID)?,
        serde_json::to_value(requirements).map_err(|_| INVALID)?,
    ))
}
