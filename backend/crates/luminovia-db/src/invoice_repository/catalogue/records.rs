//! Receipt and revision handling shared by all catalogue objects. Normal
//! editors and JSON patches acquire the same entity locks before reading.
use super::super::{canonical::canonical, period::bounded, training::receipts::fingerprint};
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub(in crate::invoice_repository) mod validate {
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
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    p_kind: String,
    p_id: String,
}
#[derive(Clone, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseCatalogueJsonApplyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Patch {
    p_kind: String,
    p_id: String,
    p_revision: String,
    p_patch: Value,
    p_request_id: String,
}

pub(super) struct Record {
    pub editable: Vec<&'static str>,
    pub values: Value,
    pub dependencies: Value,
}
impl Record {
    pub fn new(editable: Vec<&'static str>, values: Value) -> Self {
        Self {
            editable,
            values,
            dependencies: json!({}),
        }
    }
    fn snapshot(self, kind: &str, key: &str) -> Value {
        let token = canonical(&json!([
            kind,
            key,
            self.editable,
            self.values,
            self.dependencies
        ]));
        let revision = luminovia_domain::hex::encode_lower(&Sha256::digest(token));
        json!({"kind":kind,"id":key,"revision":revision,"editable":self.editable,"values":self.values})
    }
}
async fn load(
    db: &mut PgConnection,
    a: &PgRow,
    key: &str,
    kind: &str,
    write: bool,
) -> Result<Value> {
    let record = match kind {
        "company" => {
            let r = crate::invoice_repository::projection_dao::catalogue_company()
                .row_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            let mut v = Record::new(
                vec![
                    "name",
                    "country",
                    "time_zone",
                    "industry",
                    "city",
                    "tags",
                    "private_notes",
                    "archived",
                ],
                json!({
                "tags":r.try_get::<Vec<String>,_>("tags")?,"archived":flag(&r,"archived")?,
                "private_notes":r.try_get::<Option<&str>,_>("private_notes")?.unwrap_or_default()
                }),
            );
            for k in ["name", "country", "time_zone", "industry", "city"] {
                v.values[k] = json!(r.try_get::<Option<&str>, _>(k)?);
            }
            if let Some(mut policy) = company::visibility(db).await? {
                v.editable.push("assignment_customer_visibility");
                v.dependencies["assignment_visibility_revision"] = policy["revision"].take();
                policy.as_object_mut().ok_or(INVALID)?.remove("revision");
                v.values["assignment_customer_visibility"] = policy;
            }
            v
        }
        "company_lms" => {
            let s = premium::state(db).await?;
            let mut editable = vec![];
            if s["can_delegate"] == true {
                editable.extend(["entitled", "delegated"]);
                if s["entitled"] == true {
                    editable.push("active");
                }
            }
            Record {
                editable,
                values: json!({"entitled":s["entitled"],"active":s["active"],"delegated":s["delegated"]}),
                dependencies: json!({"lms_version":s["version"]}),
            }
        }
        "lecturer" => {
            if !flag(a, "users")? {
                return Err(DENIED);
            }
            let mut v = Record::new(
                vec!["display_name", "locale", "time_zone"],
                profile::load(db, a, true, write).await?,
            );
            if flag(a, "verify")? {
                let topics = bounded(
                    crate::invoice_repository::projection_dao::catalogue_topics()
                        .record_all::<(String, bool)>(&mut *db)
                        .await?,
                )?;
                v.values["expertise_topic_ids"] =
                    json!(topics.iter().map(|(id, _)| id).collect::<Vec<_>>());
                v.dependencies["verified_topic_ids"] = json!(
                    topics
                        .iter()
                        .filter(|(_, verified)| *verified)
                        .map(|(id, _)| id)
                        .collect::<Vec<_>>()
                );
                v.editable.push("expertise_topic_ids");
            }
            v
        }
        "course_template" => courses::template(db).await?,
        "course_run" => courses::run(db, a, key).await?,
        _ => return Err(BAD),
    };
    Ok(record.snapshot(kind, key))
}
async fn require(db: &mut PgConnection, key: &str, kind: &str, write: bool) -> Result<PgRow> {
    let a = actor(db, Some(key), write, kind == "lecturer").await?;
    if !(flag(&a, "admin")? || flag(&a, "management")? || flag(&a, "owner")?) {
        return Err(DENIED);
    }
    Ok(a)
}
pub(super) async fn read(db: &mut PgConnection, p: Target) -> Result<Value> {
    let key = id(&p.p_id)?;
    let a = require(db, &key, &p.p_kind, false).await?;
    load(db, &a, &key, &p.p_kind, false).await
}
pub(super) async fn apply(db: &mut PgConnection, p: Patch) -> Result<Value> {
    let key = id(&p.p_id)?;
    let kind = p.p_kind.as_str();
    let req = id(&p.p_request_id)?;
    let fields = p.p_patch.as_object().ok_or(BAD)?;
    if p.p_revision.len() != 64
        || !p
            .p_revision
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        || fields.is_empty()
        || canonical(&p.p_patch).len() > 196608
    {
        return Err(BAD);
    }
    let a = require(db, &key, kind, true).await?;
    let actor = text(&a, "id")?;
    let lock = format!("catalogue-json:{actor}:{req}");
    crate::invoice_repository::context_dao::Lock::key(&lock)
        .acquire(&mut *db)
        .await?;
    let mut native = fingerprint(&lock);
    for i in [20, 16, 12, 8] {
        native.insert(i, '-');
    }
    match kind {
        "company" | "company_lms" => {
            if kind == "company_lms" {
                premium::platform(db).await?;
            }
            company::lock(db).await?;
        }
        "lecturer" => {}
        "course_template" | "course_run" => courses::lock(db, kind, actor, &native).await?,
        _ => return Err(BAD),
    }
    let current = load(db, &a, &key, kind, true).await?;
    let digest = Sha256::digest(canonical(&json!([kind, key, p.p_revision, p.p_patch])));
    if let Some(prior) =
        crate::invoice_repository::projection_dao::catalogue_lock_receipts_for_request_id(&req)
            .scalar_optional::<Vec<u8>>(&mut *db)
            .await?
    {
        if prior != digest.as_slice() {
            return Err(STALE);
        }
        return Ok(current);
    }
    if current["revision"] != p.p_revision {
        return Err(STALE);
    }
    let mut proposed = current["values"].clone();
    let mut changed = BTreeSet::new();
    for (k, v) in fields {
        if !current["editable"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .any(|name| name == k)
        {
            return Err(DENIED);
        }
        validate::field(k, v)?;
        if proposed.get(k) != Some(v) {
            changed.insert(k.as_str());
            proposed[k] = v.clone();
        }
    }
    if !changed.is_empty() {
        match kind {
            "company" => {
                if changed.contains("assignment_customer_visibility") {
                    if proposed["archived"] == true {
                        return Err(BAD);
                    }
                    let policy = &proposed["assignment_customer_visibility"];
                    let rev = version(&company::visibility(db).await?.ok_or(DENIED)?, "revision")?;
                    company::policy(
                        db,
                        &key,
                        string(policy, "mode", 32)?,
                        version(policy, "lead_hours")?,
                        rev,
                    )
                    .await?;
                }
                if changed
                    .iter()
                    .any(|&k| k != "assignment_customer_visibility")
                {
                    company::store(db, &key, &proposed, false).await?;
                }
            }
            "company_lms" => {
                if p.p_patch["active"] == true && proposed["entitled"] == false {
                    return Err(BAD);
                }
                premium::patch(db, &key, &native, &changed, &proposed).await?;
            }
            "lecturer" => {
                if changed.iter().any(|&k| k != "expertise_topic_ids") {
                    let mut details = proposed.clone();
                    details
                        .as_object_mut()
                        .ok_or(INVALID)?
                        .remove("expertise_topic_ids");
                    profile::update(db, &key, &details).await?;
                }
                if changed.contains("expertise_topic_ids") {
                    let topics = |v: &Value| {
                        v["expertise_topic_ids"]
                            .as_array()
                            .ok_or(BAD)?
                            .iter()
                            .map(|x| id(x.as_str().ok_or(BAD)?))
                            .collect::<Result<BTreeSet<String>>>()
                    };
                    let previous = topics(&current["values"])?;
                    let next = topics(&proposed)?;
                    for topic in previous.difference(&next) {
                        profile::select(db, &key, topic, false).await?;
                    }
                    for topic in next.difference(&previous) {
                        profile::select(db, &key, topic, true).await?;
                    }
                }
            }
            _ => courses::save(db, kind, &key, &native, &changed, proposed).await?,
        }
        audit(
            db,
            &key,
            "catalogue.json.saved",
            json!({"kind":kind,"fields":changed}),
        )
        .await?;
    }
    crate::invoice_repository::insert_dao::catalogue_lock_receipts(
        &mut *db,
        req,
        digest.as_slice(),
    )
    .await?;
    if changed.is_empty() {
        return Ok(current);
    }
    context(db, &key).await?;
    load(db, &a, &key, kind, false).await
}
pub(super) fn version(v: &Value, k: &str) -> Result<i32> {
    v[k].as_u64().and_then(|n| i32::try_from(n).ok()).ok_or(BAD)
}
