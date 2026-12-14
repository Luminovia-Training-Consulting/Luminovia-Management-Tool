use super::*;
pub(in crate::invoice_repository) fn field(k: &str, v: &Value) -> Result<()> {
    if v.is_null()
        && matches!(
            k,
            "country"
                | "organisation_id"
                | "owner_organisation_id"
                | "planning_budget"
                | "teaching_language"
        )
    {
        return Ok(());
    }
    let good = match k {
        "archived" | "entitled" | "active" | "delegated" | "exam_required" => v.is_boolean(),
        "template_id" | "owner_organisation_id" | "organisation_id" => {
            id(v.as_str().ok_or(BAD)?).is_ok()
        }
        "locale" | "teaching_language" => matches!(v.as_str(), Some("de" | "en")),
        "delivery_type" => matches!(v.as_str(), Some("online" | "onsite")),
        "tags" | "topic_ids" | "expertise_topic_ids" => {
            let items = v.as_array().ok_or(BAD)?;
            if k == "tags" {
                items.len() <= 20
                    && items.iter().all(|v| {
                        v.as_str()
                            .is_some_and(|s| s.chars().count() <= 60 && !s.contains('\0'))
                    })
            } else {
                items.len() <= 50
                    && items
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| id(s).is_ok()))
            }
        }
        "sessions" => !crate::invoice_repository::exchange::schedule(v, true)?.is_empty(),
        "planning_budget" => v.is_object(),
        "assignment_customer_visibility" => {
            v.as_object().ok_or(BAD)?.len() == 2
                && matches!(
                    v["mode"].as_str(),
                    Some("inherit" | "scheduled" | "on_confirmation" | "management_only")
                )
                && version(v, "lead_hours")? <= 8760
        }
        _ => v.as_str().is_some_and(|s| !s.contains('\0')),
    };
    if good { Ok(()) } else { Err(BAD) }
}
